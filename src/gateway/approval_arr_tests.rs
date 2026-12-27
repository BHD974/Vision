use super::*;

fn target(kind: ProposalKind) -> ProposalTarget {
    match kind {
        ProposalKind::FilmAdd => ProposalTarget {
            media_type: "movie".into(),
            external_id: 42,
            source: "tmdb".into(),
        },
        _ => ProposalTarget {
            media_type: "series".into(),
            external_id: 902,
            source: "tvdb".into(),
        },
    }
}

fn approved(kind: ProposalKind) -> Proposal {
    Proposal {
        id: "test".into(),
        origin: "assistant".into(),
        input: ProposalInput {
            seasons: None,
            constraints: None,
            release: None,
            kind,
            title: "Example".into(),
            justification: "Review".into(),
            consequences: "No mutation".into(),
            target: Some(target(kind)),
        },
        created_at: 10,
        expires_at: 30,
        status: ProposalStatus::Approved,
        decided_at: Some(12),
        execution_attempted_at: None,
        execution_request_id: None,
        release_attempt: None,
        portainer_record: None,
    }
}

#[test]
fn arr_target_never_authorizes_inert_states() {
    for kind in [ProposalKind::FilmAdd, ProposalKind::SeriesAdd] {
        let mut item = approved(kind);
        assert!(arr_review_target(&item, 12).is_some());
        assert!(arr_review_target(&item, 30).is_none());
        item.decided_at = Some(9);
        assert!(arr_review_target(&item, 13).is_none());
        item.decided_at = Some(12);
        item.status = ProposalStatus::Refused;
        assert!(arr_review_target(&item, 13).is_none());
        item.status = ProposalStatus::Approved;
        item.execution_attempted_at = Some(13);
        assert!(arr_review_target(&item, 13).is_none());
        item.execution_attempted_at = None;
        item.input.target = None;
        assert!(arr_review_target(&item, 13).is_none());
    }
}

#[test]
fn arr_catalog_rejects_mismatches_and_duplicates() {
    for kind in [ProposalKind::FilmAdd, ProposalKind::SeriesAdd] {
        let t = target(kind);
        let field = if kind == ProposalKind::FilmAdd {
            "tmdbId"
        } else {
            "tvdbId"
        };
        let mut matching = json!({"id":7});
        matching[field] = json!(t.external_id);
        let mut wrong = json!({"id":8});
        wrong[field] = json!(1);
        assert_eq!(inspect_catalog(kind, &t, &[]), "absent_from_local_catalog");
        assert_eq!(
            inspect_catalog(kind, &t, &[matching.clone()]),
            "already_in_local_catalog"
        );
        assert_eq!(
            inspect_catalog(kind, &t, &[matching.clone(), matching]),
            "ambiguous_local_identity"
        );
        assert_eq!(
            inspect_catalog(kind, &t, &[wrong]),
            "absent_from_local_catalog"
        );
        assert_eq!(
            inspect_catalog(kind, &t, &[json!({"id":0})]),
            "unverified_catalog"
        );
    }
}

#[test]
fn arr_review_options_reject_duplicate_invalid_and_unbounded_entries() {
    let valid = vec![
        json!({"id":1,"path":"/media/movies"}),
        json!({"id":2,"path":"/media/movies2"}),
    ];
    assert_eq!(review_options(&valid, "path").len(), 2);
    for invalid in [
        vec![json!({"id":0,"path":"/movies"})],
        vec![json!({"id":1,"path":" "})],
        vec![json!({"id":1,"path":"\n"})],
        vec![json!({"id":1,"path":"/a"}), json!({"id":1,"path":"/b"})],
        vec![json!({"id":1,"path":"/a"}); 201],
    ] {
        assert!(review_options(&invalid, "path").is_empty());
    }
    assert_eq!(
        review_options(&[json!({"id":3,"name":"HD-1080p"})], "name").len(),
        1
    );
}

#[test]
fn arr_draft_id_must_refer_to_exactly_one_validated_choice() {
    let roots = review_options(
        &[
            json!({"id":8,"path":"/media/a"}),
            json!({"id":9,"path":"/media/b"}),
        ],
        "path",
    );
    let profiles = review_options(&[json!({"id":3,"name":"HD"})], "name");
    assert_eq!(selected_option(&roots, 8), Some("/media/a"));
    assert_eq!(selected_option(&profiles, 3), Some("HD"));
    assert_eq!(selected_option(&roots, 0), None);
    assert_eq!(selected_option(&roots, 7), None);
    assert_eq!(selected_option(&roots, 9), Some("/media/b"));
    assert_eq!(selected_option(&[], 8), None);
    assert_eq!(
        selected_option(&[json!({"id":8,"name":"a"}), json!({"id":8,"name":"b"})], 8),
        None
    );
}

#[test]
fn arr_draft_rejects_unexpected_or_non_numeric_fields() {
    for invalid in [
        r#"{"rootFolderId":8,"qualityProfileId":3,"execute":true}"#,
        r#"{"rootFolderId":"8","qualityProfileId":3}"#,
        r#"{"rootFolderId":8}"#,
    ] {
        assert!(serde_json::from_str::<ArrDraftChoice>(invalid).is_err());
    }
    let valid: ArrDraftChoice =
        serde_json::from_str(r#"{"rootFolderId":8,"qualityProfileId":3}"#).unwrap();
    assert_eq!(valid.root_folder_id, 8);
    assert_eq!(valid.quality_profile_id, 3);
}

#[test]
fn arr_catalog_never_infers_absence_from_incomplete_identity() {
    for kind in [ProposalKind::FilmAdd, ProposalKind::SeriesAdd] {
        let t = target(kind);
        let field = if kind == ProposalKind::FilmAdd {
            "tmdbId"
        } else {
            "tvdbId"
        };
        for value in [Value::Null, json!(0), json!("42")] {
            let mut item = json!({"id":7});
            item[field] = value;
            assert_eq!(inspect_catalog(kind, &t, &[item]), "unverified_catalog");
        }
        let mut item = json!({"id":7});
        item[field] = json!(1);
        assert_eq!(
            inspect_catalog(kind, &t, &[item.clone(), item]),
            "unverified_catalog"
        );
        assert_eq!(
            inspect_catalog(kind, &t, &[json!({"id":7})]),
            "unverified_catalog"
        );
    }
}

#[test]
fn arr_review_blocks_prior_attempts_across_gateway_origins() {
    for kind in [ProposalKind::FilmAdd, ProposalKind::SeriesAdd] {
        let now = 15;
        let item = approved(kind);
        let target = arr_review_target(&item, now).unwrap();
        let mut previous = item.clone();
        previous.id = "previous".into();
        previous.origin = "other-assistant".into();
        previous.execution_attempted_at = Some(13);
        assert!(prior_execution_exists(
            &[previous.clone(), item.clone()],
            &item.id,
            target
        ));
        assert!(!prior_execution_exists(
            std::slice::from_ref(&item),
            &item.id,
            target
        ));
        previous.execution_attempted_at = None;
        previous.execution_request_id = Some(77);
        assert!(prior_execution_exists(
            &[previous, item.clone()],
            &item.id,
            target
        ));
        assert!(arr_review_target(&item, now).is_some());
    }
}

#[test]
fn arr_lookup_requires_exact_external_identity_and_unadded_media() {
    for kind in [ProposalKind::FilmAdd, ProposalKind::SeriesAdd] {
        let t = target(kind);
        let field = if kind == ProposalKind::FilmAdd {
            "tmdbId"
        } else {
            "tvdbId"
        };
        let mut candidate = json!({"title":"Verified title","id":0});
        candidate[field] = json!(t.external_id);
        assert!(lookup_identity(kind, &t, &candidate));
        candidate["id"] = json!(7);
        assert!(!lookup_identity(kind, &t, &candidate));
        candidate["id"] = json!(0);
        candidate[field] = json!(1);
        assert!(!lookup_identity(kind, &t, &candidate));
        candidate[field] = json!(t.external_id);
        candidate["title"] = json!(" ");
        assert!(!lookup_identity(kind, &t, &candidate));
    }
}

#[test]
fn arr_execution_receipt_requires_positive_local_id_and_exact_external_identity() {
    for kind in [ProposalKind::FilmAdd, ProposalKind::SeriesAdd] {
        let t = target(kind);
        let field = if kind == ProposalKind::FilmAdd {
            "tmdbId"
        } else {
            "tvdbId"
        };
        let mut receipt = json!({"id":7});
        receipt[field] = json!(t.external_id);
        assert!(matches_identity(kind, &t, &receipt));
        for invalid in [json!(0), json!(-1), json!("7"), Value::Null] {
            receipt["id"] = invalid;
            assert!(!matches_identity(kind, &t, &receipt));
        }
        receipt["id"] = json!(7);
        receipt[field] = json!(1);
        assert!(!matches_identity(kind, &t, &receipt));
    }
}

#[test]
fn arr_review_rechecks_origin_and_reservation_after_catalog_reads() {
    use super::super::origin_tests::settings;

    let mut original = approved(ProposalKind::FilmAdd);
    original.expires_at = u64::MAX;
    original.origin = "key-1".into();
    let target = original.input.target.as_ref().unwrap();
    let active = settings(true, false, vec!["propose"]);
    let revoked = settings(true, true, vec!["propose"]);
    let mut records = vec![original.clone()];
    assert!(ensure_current(&records, &active, &original, target).is_ok());
    assert!(ensure_current(&records, &revoked, &original, target).is_err());
    records[0].execution_attempted_at = Some(15);
    assert!(ensure_current(&records, &active, &original, target).is_err());
    records[0].id = "independent".into();
    records.push(original.clone());
    assert!(ensure_current(&records, &active, &original, target).is_err());
}

#[test]
fn lidarr_is_manual_and_portainer_is_read_only() {
    for (kind, media, source) in [
        (ProposalKind::LidarrArtist, "artist", "lidarr"),
        (ProposalKind::PortainerRestart, "container", "portainer"),
    ] {
        let mut item = approved(kind);
        item.input.target = Some(ProposalTarget {
            media_type: media.into(),
            source: source.into(),
            external_id: 42,
        });
        let step = if kind == ProposalKind::PortainerRestart {
            "portainer_read_only"
        } else {
            "review_only_no_dispatch"
        };
        assert_eq!(next_step(&item, 15), step);
        assert!(arr_review_target(&item, 15).is_none());
        assert!(item.execution_target(15).is_none());
        assert_eq!(execution_state(&item)["executionAllowed"], false);
    }
}
