use super::*;

#[test]
fn creation_requires_explicit_confirmation() {
    let mut intent = RequestIntent {
        media_type: "tv".into(),
        media_id: 42,
        is4k: false,
        server_id: None,
        root_folder: None,
        seasons: None,
        confirmation: None,
    };
    assert!(require_confirmation(&intent).is_err());
    intent.confirmation = Some(Confirmation {
        account_id: 7,
        accepted: false,
    });
    assert!(require_confirmation(&intent).is_err());
    intent.confirmation = Some(Confirmation {
        account_id: 7,
        accepted: true,
    });
    assert!(require_confirmation(&intent).is_ok());
}

#[test]
fn preview_uses_only_complete_series_and_verified_account() {
    let mut intent = RequestIntent {
        media_type: "tv".into(),
        media_id: 42,
        is4k: false,
        server_id: None,
        root_folder: None,
        seasons: None,
        confirmation: None,
    };
    let body = complete_request_body(&intent, 7);
    assert_eq!(body["seasons"], "all");
    assert_eq!(body["userId"], 7);
    intent.media_type = "movie".into();
    assert!(complete_request_body(&intent, 7).get("seasons").is_none());
}

#[test]
fn rejects_mismatched_confirmation() {
    let mut intent = RequestIntent {
        media_type: "movie".into(),
        media_id: 42,
        is4k: false,
        server_id: None,
        root_folder: None,
        seasons: None,
        confirmation: Some(Confirmation {
            account_id: 7,
            accepted: true,
        }),
    };
    assert!(verify_confirmation(&intent, 7).is_ok());
    assert!(verify_confirmation(&intent, 8).is_err());
    intent.confirmation = Some(Confirmation {
        account_id: 7,
        accepted: false,
    });
    assert!(verify_confirmation(&intent, 7).is_err());
}

#[test]
fn partial_series_is_blocked() {
    let intent = RequestIntent {
        media_type: "tv".into(),
        media_id: 42,
        is4k: false,
        server_id: None,
        root_folder: None,
        seasons: None,
        confirmation: None,
    };
    assert!(verify_availability(
        &intent,
        &json!({"mediaInfo": {"status": 4, "requests": []}})
    )
    .is_err());
}

#[test]
fn availability_fails_closed() {
    let intent = RequestIntent {
        media_type: "movie".into(),
        media_id: 42,
        is4k: false,
        server_id: None,
        root_folder: None,
        seasons: None,
        confirmation: None,
    };
    assert!(verify_availability(&intent, &json!({})).is_err());
    assert!(verify_availability(&intent, &json!({"mediaInfo": null})).is_ok());
    assert!(verify_availability(
        &intent,
        &json!({"mediaInfo": {"status": 5, "requests": []}})
    )
    .is_err());
    assert!(verify_availability(
        &intent,
        &json!({"mediaInfo": {"status": 1, "requests": [{"is4k": false}]}})
    )
    .is_err());
    assert!(verify_availability(
        &intent,
        &json!({"mediaInfo": {"status": 1, "requests": [{"is4k": true}]}})
    )
    .is_ok());
}

#[test]
fn selected_seasons_are_exact_and_never_expand_to_all() {
    let partial = json!({
        "mediaType": "tv", "mediaId": 42, "is4k": false, "seasons": [1]
    });
    let intent = serde_json::from_value::<RequestIntent>(partial.clone()).unwrap();
    assert_eq!(complete_request_body(&intent, 7)["seasons"], json!([1]));
    let media = json!({"id":42,"seasons":[{"seasonNumber":1},{"seasonNumber":2}]});
    assert!(verify_identity(&intent, &media).is_ok());
    assert!(!seasons_match(&intent, &media, true));
    let receipt = json!({"seasons":[{"seasonNumber":1}]});
    assert!(seasons_match(&intent, &receipt, true));
    for invalid in [json!([]), json!([1, 1]), json!(null), json!([0])] {
        let mut input = partial.clone();
        input["seasons"] = invalid;
        assert!(serde_json::from_value::<RequestIntent>(input).is_err());
    }
    let full = json!({"mediaType": "tv", "mediaId": 42, "is4k": false});
    let intent = serde_json::from_value::<RequestIntent>(full).unwrap();
    assert!(validate(&intent).is_ok());
}

#[test]
fn approval_dispatch_requires_exact_standard_format_and_destination() {
    let mut intent = RequestIntent {
        media_type: "tv".into(),
        media_id: 42,
        is4k: false,
        server_id: Some(0),
        root_folder: Some("/series".into()),
        seasons: None,
        confirmation: None,
    };
    assert!(!intent.matches_target("tv", 42, None));
    intent.seasons = Some(vec![2]);
    assert!(!intent.matches_target("tv", 42, Some(&[1])));
    assert!(intent.matches_target("tv", 42, Some(&[2])));
    assert!(!intent.matches_target("movie", 42, None));
    assert!(!intent.matches_target("tv", 43, Some(&[2])));
    intent.is4k = true;
    assert!(!intent.matches_target("tv", 42, Some(&[2])));
    intent.is4k = false;
    intent.server_id = None;
    assert!(!intent.matches_target("tv", 42, Some(&[2])));
    intent.server_id = Some(0);
    intent.root_folder = Some(String::new());
    assert!(!intent.matches_target("tv", 42, Some(&[2])));
    intent.root_folder = None;
    assert!(!intent.matches_target("tv", 42, Some(&[2])));
}

#[test]
fn partial_seerr_requires_explicit_missing_seasons_and_disjoint_requests() {
    let intent: RequestIntent = serde_json::from_value(json!({
        "mediaType":"tv","mediaId":42,"seasons":[3],"is4k":false
    }))
    .unwrap();
    let mut media = json!({"mediaInfo":{"status":4,
        "seasons":[{"seasonNumber":1,"status":5},{"seasonNumber":3,"status":1}],
        "requests":[{"is4k":false,"seasons":[{"seasonNumber":1}]}]}});
    assert!(verify_availability(&intent, &media).is_ok());
    for invalid in [json!([]), json!([{}]), json!([{"seasonNumber":3}])] {
        media["mediaInfo"]["requests"][0]["seasons"] = invalid;
        assert!(verify_availability(&intent, &media).is_err());
    }
    media["mediaInfo"]["requests"] = json!([]);
    for status in [json!(5), json!(2), Value::Null] {
        media["mediaInfo"]["seasons"][1]["status"] = status;
        assert!(verify_availability(&intent, &media).is_err());
    }
}

#[test]
fn scoped_receipt_rejects_format_or_destination_substitution() {
    let intent: RequestIntent = serde_json::from_value(json!({
        "mediaType":"tv","mediaId":42,"seasons":[3],"is4k":false,"serverId":1
    }))
    .unwrap();
    let receipt = json!({"type":"tv","is4k":false,"serverId":1,"seasons":[{"seasonNumber":3}]});
    assert!(receipt_matches(&intent, &receipt));
    for (field, value) in [
        ("type", json!("movie")),
        ("is4k", json!(true)),
        ("serverId", json!(2)),
        ("seasons", json!([])),
    ] {
        let mut wrong = receipt.clone();
        wrong[field] = value;
        assert!(!receipt_matches(&intent, &wrong));
    }
    assert_eq!(refusal(409).0, StatusCode::CONFLICT);
    assert_eq!(refusal(403).0, StatusCode::FORBIDDEN);
    assert_eq!(refusal(429).0, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refusal(503).0, StatusCode::BAD_GATEWAY);
}
