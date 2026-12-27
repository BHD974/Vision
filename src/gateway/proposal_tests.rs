use super::*;

fn proposal() -> Proposal {
    let mut item = fixture();
    item.input.kind = ProposalKind::FilmAdd;
    item
}

#[test]
fn execution_requires_fresh_approved_typed_identity() {
    let mut item = proposal();
    item.input.target = Some(ProposalTarget {
        media_type: "movie".into(),
        external_id: 42,
        source: "tmdb".into(),
    });
    assert!(item.execution_target(15).is_none());
    assert!(item.decide(ProposalStatus::Approved, 15));
    assert!(item.execution_target(14).is_none());
    assert!(item.execution_target(15).is_none());
    item.input.kind = ProposalKind::SeerrRequest;
    assert_eq!(item.execution_target(15).unwrap().external_id, 42);
    assert!(item.execution_target(20).is_none());
    item.input.target = None;
    assert!(item.execution_target(16).is_none());
}

#[test]
fn only_approved_seerr_requests_can_be_dispatched() {
    let mut item = proposal();
    item.input.target = Some(ProposalTarget {
        media_type: "movie".into(),
        external_id: 42,
        source: "tmdb".into(),
    });
    assert!(item.decide(ProposalStatus::Approved, 15));
    assert!(item.execution_target(16).is_none());
    item.input.kind = ProposalKind::SeerrRequest;
    assert_eq!(item.execution_target(16).unwrap().external_id, 42);
    item.input.kind = ProposalKind::QualityReview;
    assert!(item.execution_target(16).is_none());
}

#[test]
fn attempted_proposal_cannot_authorize_another_execution_after_reload() {
    let mut item = proposal();
    item.input.target = Some(ProposalTarget {
        media_type: "movie".into(),
        external_id: 42,
        source: "tmdb".into(),
    });
    assert!(item.decide(ProposalStatus::Approved, 15));
    item.input.kind = ProposalKind::SeerrRequest;
    assert!(item.execution_target(16).is_some());
    item.execution_attempted_at = Some(16);
    let restored: Proposal = serde_json::from_str(&serde_json::to_string(&item).unwrap()).unwrap();
    assert!(restored.execution_target(17).is_none());
}

#[test]
fn seerr_dispatch_requires_a_fresh_human_decision_and_canonical_target() {
    let mut item = proposal();
    item.input.kind = ProposalKind::SeerrRequest;
    item.input.target = Some(ProposalTarget {
        media_type: "series".into(),
        external_id: 902,
        source: "tmdb".into(),
    });
    assert!(item.execution_target(11).is_none());
    assert!(item.decide(ProposalStatus::Approved, 12));
    assert!(item.execution_target(11).is_none());
    assert!(item.execution_target(12).is_none());
    item.input.seasons = Some(vec![1, 3]);
    assert_eq!(item.execution_target(12).unwrap().external_id, 902);
    assert!(item.execution_target(20).is_none());
    item.input.target.as_mut().unwrap().source = "tvdb".into();
    assert!(item.execution_target(13).is_none());
}

#[test]
fn refused_cancelled_and_attempted_seerr_requests_remain_inert() {
    for status in [ProposalStatus::Refused, ProposalStatus::Cancelled] {
        let mut item = proposal();
        item.input.kind = ProposalKind::SeerrRequest;
        item.input.target = Some(ProposalTarget {
            media_type: "movie".into(),
            external_id: 42,
            source: "tmdb".into(),
        });
        assert!(item.decide(status, 15));
        assert!(item.execution_target(16).is_none());
    }
    let mut item = proposal();
    item.input.kind = ProposalKind::SeerrRequest;
    item.input.target = Some(ProposalTarget {
        media_type: "movie".into(),
        external_id: 42,
        source: "tmdb".into(),
    });
    assert!(item.decide(ProposalStatus::Approved, 15));
    item.execution_attempted_at = Some(16);
    assert!(item.execution_target(16).is_none());
    item.execution_request_id = Some(7);
    assert!(item.execution_target(16).is_none());
}

#[test]
fn completed_dispatch_remains_non_replayable_after_reload() {
    let mut item = proposal();
    item.input.kind = ProposalKind::SeerrRequest;
    item.input.target = Some(ProposalTarget {
        media_type: "movie".into(),
        external_id: 42,
        source: "tmdb".into(),
    });
    assert!(item.decide(ProposalStatus::Approved, 15));
    assert!(item.execution_target(16).is_some());
    item.execution_request_id = Some(918);
    let persisted = serde_json::to_string(&item).unwrap();
    let reloaded: Proposal = serde_json::from_str(&persisted).unwrap();
    assert!(reloaded.execution_target(16).is_none());
    assert_eq!(reloaded.execution_request_id, Some(918));
    assert!(reloaded.execution_attempted_at.is_none());
}

#[test]
fn decisions_are_terminal_and_expiry_wins() {
    let mut item = proposal();
    assert!(item.decide(ProposalStatus::Approved, 19));
    assert!(!item.decide(ProposalStatus::Refused, 19));
    assert_eq!(item.decided_at, Some(19));
    let mut item = proposal();
    assert!(!item.decide(ProposalStatus::Approved, 20));
    assert_eq!(item.status, ProposalStatus::Expired);
    assert_eq!(item.decided_at, Some(20));
}

#[test]
fn decision_rejects_clock_rollback_before_proposal_creation() {
    let mut item = proposal();
    assert!(!item.decide(ProposalStatus::Approved, 9));
    assert_eq!(item.status, ProposalStatus::Pending);
    assert!(item.decided_at.is_none());
    assert!(item.decide(ProposalStatus::Approved, 10));
    assert_eq!(item.decided_at, Some(10));
}

#[test]
fn typed_targets_reject_unknown_sources_and_conflicting_kinds() {
    let mut input = proposal().input;
    input.target = Some(ProposalTarget {
        media_type: "movie".into(),
        external_id: 123,
        source: "tmdb".into(),
    });
    assert!(input.clone().normalize().is_some());
    input.target.as_mut().unwrap().external_id = 0;
    assert!(input.clone().normalize().is_none());
    input.target.as_mut().unwrap().external_id = 123;
    input.target.as_mut().unwrap().source = "untrusted".into();
    assert!(input.clone().normalize().is_none());
    input.target.as_mut().unwrap().source = "tmdb".into();
    input.target.as_mut().unwrap().media_type = "series".into();
    assert!(input.clone().normalize().is_none());
    input.kind = ProposalKind::SeerrRequest;
    assert!(input.clone().normalize().is_none());
    for invalid in [vec![], vec![0], vec![1, 1], vec![2, 1]] {
        input.seasons = Some(invalid);
        assert!(input.clone().normalize().is_none());
    }
    input.seasons = Some(vec![1, 3]);
    assert!(input.clone().normalize().is_some());
    input.kind = ProposalKind::QualityReview;
    assert!(input.normalize().is_none());
}

#[test]
fn series_add_is_typed_and_inert() {
    let mut item = proposal();
    item.input.kind = ProposalKind::SeriesAdd;
    item.input.target = Some(ProposalTarget {
        media_type: "series".into(),
        external_id: 42,
        source: "tvdb".into(),
    });
    assert!(item.input.clone().normalize().is_some());
    assert!(item.decide(ProposalStatus::Approved, 15));
    assert!(item.execution_target(16).is_none());
}
