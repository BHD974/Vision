use super::*;

fn fixture() -> (Target, Container, Value) {
    let target = Target {
        environment: 2,
        container_id: "a".repeat(64),
        confirm_network_risk: None,
    };
    let item = Container {
        id: target.container_id.clone(),
        names: vec!["/example".into()],
        image: "example".into(),
        state: "running".into(),
        status: "Up".into(),
    };
    let raw = json!({"Id":item.id,"Name":"/example","Config":{"Image":"example"},
        "HostConfig":{"Privileged":false,"PidMode":""},"Mounts":[]});
    (target, item, raw)
}

#[test]
fn policy_requires_exact_opt_in_and_never_grants_execution() {
    let (target, item, raw) = fixture();
    assert_eq!(
        preflight(None, &target, &item, &raw)["blockedReason"],
        "notExplicitlyAllowed"
    );
    let policy = Policy {
        binding: "test".into(),
        allowed: vec![target.clone()],
    };
    let view = preflight(Some(&policy), &target, &item, &raw);
    assert_eq!(view["reviewEligible"], true);
    assert_eq!(view["executionAllowed"], false);
    let mut other = target.clone();
    other.environment = 3;
    assert_eq!(
        preflight(Some(&policy), &other, &item, &raw)["reviewEligible"],
        false
    );
    assert!(!valid_targets(&[target.clone(), target]));
}

#[test]
fn protected_infrastructure_and_incomplete_inspection_override_opt_in() {
    let (target, mut item, raw) = fixture();
    let policy = Policy {
        binding: "test".into(),
        allowed: vec![target.clone()],
    };
    let blocked = |item: &Container, raw: &Value| {
        assert_eq!(
            preflight(Some(&policy), &target, item, raw)["reviewEligible"],
            false
        );
    };
    item.names = vec!["/Vision".into()];
    blocked(&item, &raw);
    item.names = vec!["/example".into()];
    for (field, value) in [
        ("Privileged", json!(true)),
        ("Privileged", Value::Null),
        ("PidMode", json!("host")),
    ] {
        let mut changed = raw.clone();
        changed["HostConfig"][field] = value;
        blocked(&item, &changed);
    }
    let mut changed = raw.clone();
    changed["Mounts"] = json!([{"Source":"/var/run/docker.sock","Destination":"/socket"}]);
    blocked(&item, &changed);
    let mut changed = raw;
    changed["Mounts"] = Value::Null;
    blocked(&item, &changed);
}

#[tokio::test]
async fn encrypted_policy_is_bound_to_current_portainer_configuration() {
    let dir = std::env::temp_dir().join(format!("vision-restart-policy-{}", std::process::id()));
    let c = crate::router_tests::test_state(&dir);
    let settings = Settings {
        url: "https://example.invalid".into(),
        api_key: "test-token".into(),
    };
    SETTINGS.save(&c, &settings).await.unwrap();
    let (target, _, _) = fixture();
    let stored = Policy {
        binding: binding(&settings),
        allowed: vec![target.clone()],
    };
    POLICY.save(&c, &stored).await.unwrap();
    let policy = load_for(&c, &settings, false).await.unwrap();
    assert!(policy.allowed.contains(&target));
    assert!(load_for(&c, &settings, true).await.is_none());
    assert_eq!(retired().await.0, StatusCode::GONE);
    let changed = Settings {
        api_key: "different".into(),
        ..settings
    };
    assert!(load_for(&c, &changed, false).await.is_none());
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn packaging_suffix_and_exact_clock_mounts_are_standard() {
    let (target, mut item, mut raw) = fixture();
    item.image = "example/pms-docker:stable".into();
    raw["Config"]["Image"] = json!(item.image);
    for path in ["/etc/localtime", "/etc/timezone"] {
        raw["Mounts"] = json!([{"Source":path,"Destination":path,"RW":false}]);
        let view = preflight(None, &target, &item, &raw);
        assert_eq!(view["riskLevel"], "standard");
        assert_eq!(view["blockedReason"], "notExplicitlyAllowed");
        for mode in [Value::Null, json!(true), json!("false")] {
            raw["Mounts"][0]["RW"] = mode;
            assert_eq!(critical_reason(&item, &raw), Some("sensitiveMount"));
        }
    }
    for image in ["docker:latest", "example/portainer-ce", "proxy/dockerd"] {
        assert!(protected_image(image));
    }
}

#[test]
fn fresh_inspection_overrides_a_stored_grant() {
    let (target, item, mut raw) = fixture();
    let policy = Policy {
        binding: "test".into(),
        allowed: vec![target.clone()],
    };
    for path in ["/var/run/docker.sock", "/etc/passwd", "/./etc", "/var"] {
        raw["Mounts"] = json!([{"Source":path,"Destination":"/etc/localtime","RW":false}]);
        let view = preflight(Some(&policy), &target, &item, &raw);
        assert_eq!(view["riskLevel"], "critical");
        assert_eq!(view["reviewEligible"], false);
    }
    raw["Mounts"] = json!([]);
    raw["HostConfig"]["CapAdd"] = json!(["CAP_SYS_ADMIN"]);
    assert_eq!(critical_reason(&item, &raw), Some("elevatedCapabilities"));
    raw["HostConfig"]["CapAdd"] = json!([]);
    raw["Name"] = json!("/other");
    assert_eq!(critical_reason(&item, &raw), Some("identityMismatch"));
}

#[tokio::test]
async fn retained_delegations_are_read_only_and_installation_bound() {
    let dir = std::env::temp_dir().join(format!("vision-delegation-{}", std::process::id()));
    let c = crate::router_tests::test_state(&dir);
    let settings = Settings {
        url: "https://example.invalid".into(),
        api_key: "test-token".into(),
    };
    let (target, _, _) = fixture();
    let snapshot = Policy {
        binding: binding(&settings),
        allowed: vec![target],
    };
    DELEGATION.save(&c, &snapshot).await.unwrap();
    for _ in 0..2 {
        assert_eq!(retired().await.0, StatusCode::GONE);
        let saved = load_for(&c, &settings, true).await.unwrap();
        assert_eq!(saved.allowed, snapshot.allowed);
        assert!(load_for(&c, &settings, false).await.is_none());
    }
    let changed = Settings {
        api_key: "changed".into(),
        ..settings
    };
    assert!(load_for(&c, &changed, true).await.is_none());
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn network_files_require_exact_consent_and_never_mask_control_access() {
    let (target, item, mut raw) = fixture();
    for path in ["/etc/hosts", "/etc/resolv.conf"] {
        let config = json!({"Source":path,"Destination":path,"RW":false});
        raw["Mounts"] = json!([config]);
        let view = preflight(None, &target, &item, &raw);
        assert_eq!(view["riskLevel"], "sensitive");
        assert_eq!(view["reviewEligible"], false);
        let ordinary = Policy {
            binding: "test".into(),
            allowed: vec![target.clone()],
        };
        let old = preflight(Some(&ordinary), &target, &item, &raw);
        assert_eq!(old["reviewEligible"], false);
        let mut grant = target.clone();
        grant.confirm_network_risk = serde_json::from_value(view["networkRisk"].clone()).unwrap();
        assert!(!valid_targets(&[target.clone(), grant.clone()]));
        let policy = Policy {
            binding: "test".into(),
            allowed: vec![grant],
        };
        let check = |raw: &Value| preflight(Some(&policy), &target, &item, raw);
        assert_eq!(check(&raw)["reviewEligible"], true);
        let other = if path == "/etc/hosts" {
            "/etc/resolv.conf"
        } else {
            "/etc/hosts"
        };
        let extra = json!({"Source":other,"Destination":other,"RW":false});
        raw["Mounts"] = json!([config, extra]);
        assert_eq!(check(&raw)["networkRisk"], "both");
        assert_eq!(check(&raw)["reviewEligible"], false);
        raw["Mounts"] = json!([]);
        assert_eq!(check(&raw)["reviewEligible"], false);
        let socket = json!({"Source":"/var/run/docker.sock","Destination":"/control","RW":false});
        raw["Mounts"] = json!([config, socket]);
        assert_eq!(critical_reason(&item, &raw), Some("sensitiveMount"));
    }
}
