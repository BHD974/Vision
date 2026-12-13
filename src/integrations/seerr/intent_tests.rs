use super::*;

#[test]
fn creation_requires_explicit_confirmation() {
    let mut intent = RequestIntent {
        media_type: "tv".into(),
        media_id: 42,
        is4k: false,
        server_id: None,
        root_folder: None,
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
fn rejects_partial_request_parameters() {
    let partial = json!({
        "mediaType": "tv", "mediaId": 42, "is4k": false, "seasons": [1]
    });
    assert!(serde_json::from_value::<RequestIntent>(partial).is_err());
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
        confirmation: None,
    };
    assert!(intent.matches_target("tv", 42));
    assert!(!intent.matches_target("movie", 42));
    assert!(!intent.matches_target("tv", 43));
    intent.is4k = true;
    assert!(!intent.matches_target("tv", 42));
    intent.is4k = false;
    intent.server_id = None;
    assert!(!intent.matches_target("tv", 42));
    intent.server_id = Some(0);
    intent.root_folder = Some(String::new());
    assert!(!intent.matches_target("tv", 42));
    intent.root_folder = None;
    assert!(!intent.matches_target("tv", 42));
}
