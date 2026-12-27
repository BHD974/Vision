use super::*;

fn sample(status: ProposalStatus) -> Proposal {
    let now = crate::security::session::now();
    Proposal {
        id: "proposal".into(),
        origin: "muse".into(),
        input: ProposalInput {
            seasons: None,
            constraints: None,
            release: None,
            kind: ProposalKind::SeerrRequest,
            title: "Test film".into(),
            justification: "Reviewed".into(),
            consequences: "Seerr request".into(),
            target: Some(ProposalTarget {
                media_type: "movie".into(),
                external_id: 42,
                source: "tmdb".into(),
            }),
        },
        created_at: now.saturating_sub(100),
        expires_at: now.saturating_add(100),
        status,
        decided_at: Some(now.saturating_sub(20)),
        execution_attempted_at: None,
        execution_request_id: None,
        release_attempt: None,
        portainer_record: None,
    }
}

fn settings() -> GatewaySettings {
    GatewaySettings {
        enabled: true,
        mcp_enabled: true,
        keys: vec![GatewayKey {
            id: "muse".into(),
            label: "Muse".into(),
            token_sha256: digest_token("test-only-token"),
            scopes: vec!["propose".into()],
            created_at: 1,
            revoked: false,
        }],
    }
}

#[test]
fn approved_typed_seerr_requires_active_origin_and_fresh_decision() {
    let now = crate::security::session::now();
    let item = sample(ProposalStatus::Approved);
    let mut origin = settings();
    assert!(eligible_for_confirmation(std::slice::from_ref(&item), &item, &origin, now).is_some());
    origin.enabled = false;
    assert!(eligible_for_confirmation(std::slice::from_ref(&item), &item, &origin, now).is_none());
    origin.enabled = true;
    origin.keys[0].revoked = true;
    assert!(eligible_for_confirmation(std::slice::from_ref(&item), &item, &origin, now).is_none());
    origin.keys[0].revoked = false;
    origin.keys[0].scopes = vec!["status".into()];
    assert!(eligible_for_confirmation(std::slice::from_ref(&item), &item, &origin, now).is_none());
    origin.keys[0].scopes = vec!["propose".into()];
    let mut expired = item.clone();
    expired.expires_at = now;
    assert!(
        eligible_for_confirmation(std::slice::from_ref(&expired), &expired, &origin, now).is_none()
    );
    let mut malformed = item.clone();
    malformed.decided_at = Some(now.saturating_add(1));
    assert!(
        eligible_for_confirmation(std::slice::from_ref(&malformed), &malformed, &origin, now)
            .is_none()
    );
}

#[test]
fn declined_or_inert_proposals_never_become_dispatchable() {
    let now = crate::security::session::now();
    for state in [
        ProposalStatus::Pending,
        ProposalStatus::Refused,
        ProposalStatus::Cancelled,
        ProposalStatus::Expired,
    ] {
        let item = sample(state);
        assert!(
            eligible_for_confirmation(std::slice::from_ref(&item), &item, &settings(), now)
                .is_none()
        );
    }
    let mut item = sample(ProposalStatus::Approved);
    item.input.kind = ProposalKind::FilmAdd;
    assert!(
        eligible_for_confirmation(std::slice::from_ref(&item), &item, &settings(), now).is_none()
    );
    item.input.kind = ProposalKind::SeerrRequest;
    item.execution_attempted_at = Some(now);
    assert!(
        eligible_for_confirmation(std::slice::from_ref(&item), &item, &settings(), now).is_none()
    );
    item.execution_attempted_at = None;
    item.execution_request_id = Some(77);
    assert!(
        eligible_for_confirmation(std::slice::from_ref(&item), &item, &settings(), now).is_none()
    );
}

#[test]
fn another_origin_prior_attempt_blocks_same_canonical_target() {
    let now = crate::security::session::now();
    let item = sample(ProposalStatus::Approved);
    let mut previous = item.clone();
    previous.id = "previous".into();
    previous.origin = "other-assistant".into();
    previous.execution_attempted_at = Some(now.saturating_sub(1));
    assert!(
        eligible_for_confirmation(&[previous, item.clone()], &item, &settings(), now).is_none()
    );
}

#[test]
fn disjoint_seasons_are_independent_but_legacy_or_overlapping_intents_block() {
    let mut previous = sample(ProposalStatus::Approved);
    previous.input.target.as_mut().unwrap().media_type = "series".into();
    previous.input.seasons = Some(vec![1, 2]);
    previous.execution_attempted_at = Some(previous.created_at);
    let mut current = previous.clone();
    current.id = "new".into();
    current.execution_attempted_at = None;
    let blocked = |other: &Proposal, item: &Proposal| {
        let target = item.input.target.as_ref().unwrap();
        prior_execution_exists(&[other.clone(), item.clone()], &item.id, target)
    };
    current.input.seasons = Some(vec![3]);
    assert!(!blocked(&previous, &current));
    current.input.seasons = Some(vec![2, 3]);
    assert!(blocked(&previous, &current));
    previous.input.seasons = None;
    assert!(blocked(&previous, &current));
}
