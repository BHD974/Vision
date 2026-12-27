use super::*;

#[test]
fn fresh_arr_approvals_advertise_validated_review_not_direct_execution() {
    let now = crate::security::session::now();
    for (kind, media_type, source) in [
        (ProposalKind::FilmAdd, "movie", "tmdb"),
        (ProposalKind::SeriesAdd, "series", "tvdb"),
    ] {
        let mut item = Proposal {
            id: "arr-review".into(),
            origin: "test".into(),
            input: ProposalInput {
                seasons: None,
                constraints: None,
                release: None,
                kind,
                title: "ARR review".into(),
                justification: "Test".into(),
                consequences: "Aucune".into(),
                target: None,
            },
            created_at: 1,
            expires_at: 2,
            status: ProposalStatus::Pending,
            decided_at: None,
            execution_attempted_at: None,
            execution_request_id: None,
            release_attempt: None,
            portainer_record: None,
        };
        item.input.kind = kind;
        item.input.target = Some(ProposalTarget {
            media_type: media_type.into(),
            external_id: 42,
            source: source.into(),
        });
        item.created_at = now.saturating_sub(30);
        item.expires_at = now.saturating_add(100);
        assert!(item.decide(ProposalStatus::Approved, now));
        let state = execution_state(&item);
        assert_eq!(state["hasFreshApprovedTarget"], true);
        assert_eq!(state["executionAllowed"], false);
        assert_eq!(next_step(&item, now), "open_vision_arr_readonly_preflight");
        item.execution_attempted_at = Some(now);
        assert_eq!(execution_state(&item)["hasFreshApprovedTarget"], false);
        assert_eq!(next_step(&item, now), "investigate_unknown_outcome");
    }
}

#[test]
fn attempted_movie_add_does_not_block_seerr_request() {
    let target = ProposalTarget {
        media_type: "movie".into(),
        external_id: 42,
        source: "tmdb".into(),
    };
    let prior = Proposal {
        id: "prior".into(),
        origin: "first".into(),
        input: ProposalInput {
            kind: ProposalKind::FilmAdd,
            title: "Movie".into(),
            justification: "Test".into(),
            consequences: "Test".into(),
            target: Some(target.clone()),
            seasons: None,
            constraints: None,
            release: None,
        },
        created_at: 1,
        expires_at: 100,
        status: ProposalStatus::Approved,
        decided_at: Some(2),
        execution_attempted_at: Some(3),
        execution_request_id: None,
        release_attempt: None,
        portainer_record: None,
    };
    let mut current = prior.clone();
    current.id = "current".into();
    current.origin = "second".into();
    current.execution_attempted_at = None;
    assert!(prior_execution_exists(
        &[prior.clone(), current.clone()],
        "current",
        &target
    ));
    current.input.kind = ProposalKind::SeerrRequest;
    assert!(!prior_execution_exists(
        &[prior, current],
        "current",
        &target
    ));
}
