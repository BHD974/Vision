use super::*;

fn record(id: &str, status: ProposalStatus) -> Proposal {
    Proposal {
        id: id.into(),
        origin: "test".into(),
        input: ProposalInput {
            seasons: None,
            constraints: None,
            release: None,
            kind: ProposalKind::FilmAdd,
            title: id.into(),
            justification: "Test".into(),
            consequences: "Aucune".into(),
            target: None,
        },
        created_at: 1,
        expires_at: 2,
        status,
        decided_at: None,
        execution_attempted_at: None,
        execution_request_id: None,
        release_attempt: None,
        portainer_record: None,
    }
}

#[test]
fn approval_decision_never_implies_execution() {
    let mut item = record("Review", ProposalStatus::Pending);
    let pending = execution_state(&item);
    assert_eq!(pending["state"], "not_executed");
    assert_eq!(pending["humanDecision"], "pending");
    assert_eq!(pending["executionAttempted"], false);
    assert!(item.decide(ProposalStatus::Approved, 1));
    let approved = execution_state(&item);
    assert_eq!(approved["humanDecision"], "approved");
    assert_eq!(approved["state"], "not_executed");
    assert_eq!(approved["executionAllowed"], false);
    assert_eq!(approved["requiresSeparateExecutionAuthorization"], true);
}

#[test]
fn typed_identity_prevents_duplicate_pending_requests_across_titles() {
    let mut existing = record("Original name", ProposalStatus::Pending);
    existing.input.target = Some(ProposalTarget {
        media_type: "movie".into(),
        external_id: 42,
        source: "tmdb".into(),
    });
    let mut same_identity = existing.input.clone();
    same_identity.title = "Translated name".into();
    assert!(same_pending_intent(&existing, &same_identity));
    same_identity.target.as_mut().unwrap().external_id = 43;
    assert!(!same_pending_intent(&existing, &same_identity));
    same_identity.target = None;
    same_identity.title = "original NAME".into();
    assert!(!same_pending_intent(&existing, &same_identity));
    existing.status = ProposalStatus::Approved;
    assert!(!same_pending_intent(&existing, &same_identity));
}

#[test]
fn typed_and_legacy_requests_do_not_share_unverified_title_identity() {
    let mut existing = record("Same title", ProposalStatus::Pending);
    let mut incoming = existing.input.clone();
    incoming.target = Some(ProposalTarget {
        media_type: "movie".into(),
        external_id: 42,
        source: "tmdb".into(),
    });
    assert!(!same_pending_intent(&existing, &incoming));
    existing.input.target = incoming.target.clone();
    incoming.target.as_mut().unwrap().external_id = 43;
    assert!(!same_pending_intent(&existing, &incoming));
    incoming.target = existing.input.target.clone();
    assert!(same_pending_intent(&existing, &incoming));
    existing.status = ProposalStatus::Refused;
    assert!(!same_pending_intent(&existing, &incoming));
}

#[test]
fn legacy_title_duplicates_ignore_case_and_repeated_whitespace_only() {
    let existing = record("  Spider-Man   No Way Home ", ProposalStatus::Pending);
    let mut incoming = existing.input.clone();
    incoming.title = "spider-man no  way  home".into();
    assert!(same_pending_intent(&existing, &incoming));
    incoming.title = "Spider Man No Way Home".into();
    assert!(!same_pending_intent(&existing, &incoming));
    incoming.title = "Spider-Man No Way Home 2".into();
    assert!(!same_pending_intent(&existing, &incoming));
    incoming.title = "spider-man no way home".into();
    incoming.kind = ProposalKind::QualityReview;
    assert!(!same_pending_intent(&existing, &incoming));
}

#[test]
fn duplicate_pending_intent_is_scoped_to_its_gateway_origin() {
    let mut existing = record("A film", ProposalStatus::Pending);
    existing.origin = "assistant-a".into();
    let mut incoming = existing.input.clone();
    incoming.title = "a  film".into();
    assert!(same_pending_intent(&existing, &incoming));
    let records = vec![existing];
    assert!(origin_has_pending_intent(
        &records,
        "assistant-a",
        &incoming
    ));
    assert!(!origin_has_pending_intent(
        &records,
        "assistant-b",
        &incoming
    ));
}

#[test]
fn capacity_preserves_pending_and_removes_oldest_terminal() {
    let mut records = vec![
        record("pending", ProposalStatus::Pending),
        record("old", ProposalStatus::Approved),
        record("new", ProposalStatus::Refused),
    ];
    assert!(make_room(&mut records, 3, 1));
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].id, "pending");
    assert_eq!(records[1].id, "new");
}

#[test]
fn one_origin_cannot_fill_all_pending_proposals() {
    let mut records: Vec<Proposal> = (0..MAX_PENDING_PER_ORIGIN)
        .map(|index| {
            let mut item = record(&format!("first-{index}"), ProposalStatus::Pending);
            item.origin = "first".into();
            item
        })
        .collect();
    assert!(!origin_has_capacity(&records, "first"));
    assert!(origin_has_capacity(&records, "second"));
    records[0].status = ProposalStatus::Expired;
    assert!(origin_has_capacity(&records, "first"));
    records.push(record("second", ProposalStatus::Pending));
    assert!(origin_has_capacity(&records, "second"));
}

#[test]
fn capacity_preserves_fresh_typed_approvals_until_expiry() {
    let mut item = record("approved", ProposalStatus::Pending);
    item.input.kind = ProposalKind::SeerrRequest;
    item.input.target = Some(ProposalTarget {
        media_type: "movie".into(),
        external_id: 42,
        source: "tmdb".into(),
    });
    assert!(item.decide(ProposalStatus::Approved, 1));
    let mut records = vec![item];
    let before = records.clone();
    assert!(!make_room(&mut records, 1, 1));
    assert_eq!(records, before);
    assert!(make_room(&mut records, 1, 2));
    assert!(records.is_empty());
}

#[test]
fn past_dispatch_blocks_a_second_origin_from_replaying_same_target() {
    let mut previous = record("Original", ProposalStatus::Approved);
    previous.id = "previous".into();
    previous.origin = "assistant-a".into();
    previous.input.kind = ProposalKind::SeerrRequest;
    previous.input.target = Some(ProposalTarget {
        media_type: "movie".into(),
        external_id: 42,
        source: "tmdb".into(),
    });
    previous.execution_attempted_at = Some(1);
    let target = previous.input.target.clone().unwrap();
    let mut other = previous.clone();
    other.id = "another".into();
    other.origin = "assistant-b".into();
    other.execution_attempted_at = None;
    other.execution_request_id = None;
    let records = vec![previous, other];
    assert!(prior_execution_exists(&records, "another", &target));
    assert!(!prior_execution_exists(&records, "previous", &target));
    let different_target = ProposalTarget {
        external_id: 43,
        ..target
    };
    assert!(!prior_execution_exists(
        &records,
        "another",
        &different_target
    ));
}

#[test]
fn submitted_seerr_request_blocks_replay_after_reload() {
    let mut previous = record("Submitted", ProposalStatus::Approved);
    previous.id = "submitted".into();
    previous.input.kind = ProposalKind::SeerrRequest;
    previous.input.target = Some(ProposalTarget {
        media_type: "series".into(),
        external_id: 902,
        source: "tmdb".into(),
    });
    previous.execution_request_id = Some(77);
    let restored: Proposal =
        serde_json::from_str(&serde_json::to_string(&previous).unwrap()).unwrap();
    let target = restored.input.target.clone().unwrap();
    assert!(prior_execution_exists(&[restored], "new-proposal", &target));
}

#[test]
fn uncertain_seerr_attempt_remains_non_replayable_after_reload() {
    let mut previous = record("Uncertain", ProposalStatus::Approved);
    previous.id = "uncertain".into();
    previous.input.kind = ProposalKind::SeerrRequest;
    previous.input.target = Some(ProposalTarget {
        media_type: "movie".into(),
        external_id: 42,
        source: "tmdb".into(),
    });
    previous.execution_attempted_at = Some(1);
    let restored: Proposal =
        serde_json::from_str(&serde_json::to_string(&previous).unwrap()).unwrap();
    let target = restored.input.target.clone().unwrap();
    assert!(prior_execution_exists(&[restored], "new-proposal", &target));
}

#[test]
fn refused_cancelled_and_expired_seerr_approvals_remain_inert_after_reload() {
    for decision in [
        ProposalStatus::Refused,
        ProposalStatus::Cancelled,
        ProposalStatus::Expired,
    ] {
        let mut item = record("No dispatch", ProposalStatus::Pending);
        item.input.kind = ProposalKind::SeerrRequest;
        item.input.target = Some(ProposalTarget {
            media_type: "movie".into(),
            external_id: 42,
            source: "tmdb".into(),
        });
        if decision == ProposalStatus::Expired {
            item.expire(2);
        } else {
            assert!(item.decide(decision, 1));
        }
        let restored: Proposal =
            serde_json::from_str(&serde_json::to_string(&item).unwrap()).unwrap();
        assert_eq!(restored.status, decision);
        assert!(restored.execution_target(1).is_none());
        assert!(restored.execution_target(3).is_none());
        assert!(restored.execution_attempted_at.is_none());
        assert!(restored.execution_request_id.is_none());
    }
}

#[test]
fn attempted_records_are_not_evicted_or_reported_as_unexecuted() {
    let mut item = record("attempted", ProposalStatus::Approved);
    item.execution_attempted_at = Some(1);
    assert!(!can_evict(&item, 100));
    assert_eq!(execution_state(&item)["state"], "outcome_unknown");
    assert_eq!(execution_state(&item)["executionAttempted"], true);
}

#[test]
fn capacity_refuses_to_remove_pending_records() {
    let mut records = vec![record("pending", ProposalStatus::Pending)];
    let before = records.clone();
    assert!(!make_room(&mut records, 1, 1));
    assert_eq!(records, before);
}

#[test]
fn assistant_facing_execution_state_names_action_and_trusted_decision() {
    let mut item = record("test", ProposalStatus::Pending);
    item.input.kind = ProposalKind::SeriesAdd;
    item.input.target = Some(ProposalTarget {
        media_type: "series".into(),
        external_id: 42,
        source: "tvdb".into(),
    });
    let pending = execution_state(&item);
    assert_eq!(pending["actionKind"], "series_add");
    assert_eq!(pending["target"]["externalId"], 42);
    assert_eq!(pending["humanAuthorizationSource"], "none");
    assert_eq!(pending["executionAllowed"], false);
    assert!(item.decide(ProposalStatus::Approved, 1));
    let approved = execution_state(&item);
    assert_eq!(approved["humanAuthorizationSource"], "vision_session");
    assert_eq!(approved["state"], "not_executed");
}

#[test]
fn denied_and_expired_decisions_never_report_human_authorization() {
    for status in [
        ProposalStatus::Refused,
        ProposalStatus::Cancelled,
        ProposalStatus::Expired,
    ] {
        let mut item = record("denied", ProposalStatus::Pending);
        if status == ProposalStatus::Expired {
            item.expire(2);
        } else {
            assert!(item.decide(status, 1));
        }
        let state = execution_state(&item);
        assert_eq!(
            state["humanDecision"],
            serde_json::to_value(status).unwrap()
        );
        assert_eq!(state["humanAuthorizationSource"], "none");
        assert_eq!(state["executionAllowed"], false);
    }
}

#[test]
fn expired_approved_proposal_does_not_report_fresh_authorization() {
    let mut item = record("previous approval", ProposalStatus::Pending);
    assert!(item.decide(ProposalStatus::Approved, 1));
    item.expires_at = 1;
    let state = execution_state(&item);
    assert_eq!(state["humanDecision"], "approved");
    assert_eq!(state["approvalStillFresh"], false);
    assert_eq!(state["executionAllowed"], false);
}

#[test]
fn muse_review_phase_never_confuses_decision_with_execution() {
    let now = crate::security::session::now();
    let mut item = record("Muse", ProposalStatus::Pending);
    item.created_at = now.saturating_sub(30);
    item.expires_at = now.saturating_add(100);
    assert_eq!(execution_state(&item)["reviewPhase"], "pending");
    assert!(item.decide(ProposalStatus::Approved, now));
    assert_eq!(
        execution_state(&item)["reviewPhase"],
        "approved_not_executed"
    );
    assert_eq!(execution_state(&item)["executionAllowed"], false);
    item.execution_attempted_at = Some(now);
    assert_eq!(execution_state(&item)["reviewPhase"], "outcome_unknown");
    item.execution_request_id = Some(42);
    assert_eq!(execution_state(&item)["reviewPhase"], "submitted");
    item.execution_request_id = None;
    item.execution_attempted_at = None;
    item.status = ProposalStatus::Refused;
    assert_eq!(execution_state(&item)["reviewPhase"], "refused");
    item.status = ProposalStatus::Cancelled;
    assert_eq!(execution_state(&item)["reviewPhase"], "cancelled");
    item.status = ProposalStatus::Expired;
    assert_eq!(execution_state(&item)["reviewPhase"], "expired");
    item.status = ProposalStatus::Pending;
    item.expires_at = now;
    assert_eq!(execution_state(&item)["reviewPhase"], "expired");
}

#[test]
fn assistant_inbox_filters_before_paginating_and_cannot_select_another_origin() {
    let mut own = record("own", ProposalStatus::Pending);
    own.origin = "muse".into();
    own.input.kind = ProposalKind::SeerrRequest;
    let mut foreign = own.clone();
    foreign.id = "foreign".into();
    foreign.origin = "other-assistant".into();
    let mut other_kind = own.clone();
    other_kind.id = "other-kind".into();
    other_kind.input.kind = ProposalKind::QualityReview;
    let records = vec![own, foreign, other_kind];

    let filtered = scoped_proposals(
        &records,
        "muse",
        Some(ProposalStatus::Pending),
        Some(ProposalKind::SeerrRequest),
    );
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, "own");
    assert_eq!(
        scoped_proposals(&records, "other-assistant", None, None).len(),
        1
    );
    assert!(scoped_proposals(&records, "unknown", None, None).is_empty());
}

#[path = "approval_receipt_tests.rs"]
mod receipt;
