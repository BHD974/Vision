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

#[test]
fn execution_grants_never_imply_each_other_or_private_history() {
    let origin = GrantedOrigin("key-1".into());
    let credential = GrantedCredential::for_test("test-only-token");
    let scopes: Vec<_> = SCOPES
        .into_iter()
        .filter(|scope| scope.starts_with("execute_"))
        .collect();
    assert!(!scopes.is_empty());
    for &grant in &scopes {
        let mut current = settings(true, false, vec!["mcp", grant]);
        current.mcp_enabled = true;
        for &requested in &scopes {
            assert_eq!(
                credential.still_authorized(&current, &origin, requested),
                requested == grant
            );
        }
        for scope in ["personal_history", "global_history", "propose"] {
            assert!(!credential.still_authorized(&current, &origin, scope));
        }
        let other = GrantedOrigin("other".into());
        assert!(!credential.still_authorized(&current, &other, grant));
        current.keys[0].revoked = true;
        assert!(!credential.still_authorized(&current, &origin, grant));
        current.keys[0].revoked = false;
        current.keys[0].token_sha256 = digest_token("replacement");
        assert!(!credential.still_authorized(&current, &origin, grant));
    }
}
