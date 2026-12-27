use super::*;

pub(super) fn settings(enabled: bool, revoked: bool, scopes: Vec<&str>) -> GatewaySettings {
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
            seasons: None,
            constraints: None,
            release: None,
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
        release_attempt: None,
        portainer_record: None,
    };
    assert!(!can_evict(&item, 100));
    let before = vec![item.clone()];
    let mut records = before.clone();
    assert!(!make_room(&mut records, 1, 100));
    assert_eq!(records, before);
}

#[test]
fn permission_removal_affects_only_the_selected_proposal_origin() {
    let mut config = settings(true, false, vec!["propose"]);
    let mut other = config.keys[0].clone();
    other.id = "key-2".into();
    config.keys.push(other);
    config.keys[0].scopes.clear();
    assert!(!origin_can_execute(&config, "key-1"));
    assert!(origin_can_execute(&config, "key-2"));
}
