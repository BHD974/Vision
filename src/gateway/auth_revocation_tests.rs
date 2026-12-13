use super::*;

fn settings(enabled: bool, revoked: bool, scopes: Vec<&str>) -> GatewaySettings {
    GatewaySettings {
        enabled,
        mcp_enabled: false,
        keys: vec![GatewayKey {
            id: "key-1".into(),
            label: "Test".into(),
            token_sha256: digest_token("test-only-token"),
            scopes: scopes.into_iter().map(str::to_owned).collect(),
            created_at: 1,
            revoked,
        }],
    }
}

#[test]
fn revoked_disabled_or_scope_removed_key_cannot_dispatch() {
    assert!(key_still_authorized(
        &settings(true, false, vec!["context"]),
        "key-1",
        "context"
    ));
    assert!(!key_still_authorized(
        &settings(true, true, vec!["context"]),
        "key-1",
        "context"
    ));
    assert!(!key_still_authorized(
        &settings(false, false, vec!["context"]),
        "key-1",
        "context"
    ));
    assert!(!key_still_authorized(
        &settings(true, false, vec!["status"]),
        "key-1",
        "context"
    ));
    assert!(!key_still_authorized(
        &settings(true, false, vec!["context"]),
        "unknown",
        "context"
    ));
}

#[test]
fn replacing_a_key_token_invalidates_the_old_token_hash() {
    let mut current = settings(true, false, vec!["mcp", "propose"]);
    let old_hash = digest_token("test-only-token");
    assert!(authorized_scopes(&current, "key-1", "mcp", &old_hash).is_some());
    current.keys[0].token_sha256 = digest_token("rotated-token");
    assert!(authorized_scopes(&current, "key-1", "mcp", &old_hash).is_none());
    let new_hash = digest_token("rotated-token");
    assert!(authorized_scopes(&current, "key-1", "mcp", &new_hash).is_some());
}
