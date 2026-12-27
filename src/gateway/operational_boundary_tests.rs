use super::*;

#[test]
fn legacy_gateway_configuration_does_not_grant_execution() {
    let settings: GatewaySettings = serde_json::from_value(serde_json::json!({
        "enabled": true,
        "mcp_enabled": true,
        "keys": [{
            "id": "test",
            "label": "Test assistant",
            "token_sha256": digest_token("test-only"),
            "scopes": ["mcp", "propose", "preview", "libraries"],
            "created_at": 1,
            "revoked": false
        }]
    }))
    .unwrap();
    assert_eq!(settings.keys.len(), 1);
    assert!(!settings.keys[0]
        .scopes
        .iter()
        .any(|scope| scope.contains("execute")));
}

#[test]
fn proposal_cannot_supply_its_own_human_authorization() {
    let input = serde_json::json!({
        "kind": "film_add",
        "title": "Example film",
        "justification": "Example",
        "consequences": "Add only",
        "target": {"mediaType": "movie", "externalId": 42, "source": "tmdb"}
    });
    let proposal: proposal::ProposalInput = serde_json::from_value(input.clone()).unwrap();
    assert!(proposal.normalize().is_some());

    for (field, value) in [
        ("userApproved", serde_json::json!(true)),
        ("origin", serde_json::json!("admin")),
        ("status", serde_json::json!("approved")),
        ("decidedAt", serde_json::json!(1)),
        ("humanSession", serde_json::json!("admin")),
        ("authorization", serde_json::json!("trusted")),
        ("executionAllowed", serde_json::json!(true)),
        ("executionAttemptedAt", serde_json::json!(1)),
        ("assistantId", serde_json::json!("another-assistant")),
        ("expiresAt", serde_json::json!(9999999999u64)),
    ] {
        let mut spoofed = input.clone();
        spoofed[field] = value;
        assert!(
            serde_json::from_value::<proposal::ProposalInput>(spoofed).is_err(),
            "proposal accepted server-owned field {field}"
        );
    }
}

#[test]
fn legacy_portainer_commands_are_no_longer_advertised() {
    assert!(SCOPES.contains(&"portainer"));
    for retired in ["execute_portainer_start", "execute_portainer_restart"] {
        assert!(!SCOPES.contains(&retired));
    }
    let schema = operation_confirmation::schema().to_string();
    assert!(!schema.contains("container_control"));
}
