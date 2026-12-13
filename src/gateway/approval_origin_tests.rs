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
fn only_active_propose_scoped_origin_can_dispatch() {
    let allowed = settings(true, false, vec!["mcp", "propose"]);
    assert!(origin_can_execute(&allowed, "key-1"));
    for scopes in [vec![], vec!["mcp"], vec!["libraries"], vec!["status"]] {
        assert!(!origin_can_execute(&settings(true, false, scopes), "key-1"));
    }
    assert!(!origin_can_execute(
        &settings(true, true, vec!["propose"]),
        "key-1"
    ));
    assert!(!origin_can_execute(
        &settings(false, false, vec!["propose"]),
        "key-1"
    ));
}

#[test]
fn revoked_origin_never_authorizes_approved_execution() {
    let enabled = settings(true, false, vec!["propose"]);
    assert!(origin_can_execute(&enabled, "key-1"));
    assert!(!origin_can_execute(
        &settings(true, true, vec!["propose"]),
        "key-1"
    ));
    assert!(!origin_can_execute(
        &settings(false, false, vec!["propose"]),
        "key-1"
    ));
    assert!(!origin_can_execute(
        &settings(true, false, vec!["status"]),
        "key-1"
    ));
    assert!(!origin_can_execute(&enabled, "another-key"));
}

#[test]
fn completed_seerr_requests_remain_in_history_even_without_attempt_timestamp() {
    let item = Proposal {
        id: "submitted".into(),
        origin: "key-1".into(),
        input: ProposalInput {
            kind: ProposalKind::SeerrRequest,
            title: "Movie".into(),
            justification: "Reviewed".into(),
            consequences: "Seerr request".into(),
            target: Some(ProposalTarget {
                media_type: "movie".into(),
                external_id: 42,
                source: "tmdb".into(),
            }),
        },
        created_at: 1,
        expires_at: 2,
        status: ProposalStatus::Approved,
        decided_at: Some(1),
        execution_attempted_at: None,
        execution_request_id: Some(77),
    };
    assert!(!can_evict(&item, 100));
    let before = vec![item.clone()];
    let mut records = before.clone();
    assert!(!make_room(&mut records, 1, 100));
    assert_eq!(records, before);
}
