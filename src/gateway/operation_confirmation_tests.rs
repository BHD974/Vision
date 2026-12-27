use super::*;

async fn change(
    gateway: &GatewayState,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    request: Request,
) -> Result<Value, ApiError> {
    change_with_evidence(gateway, origin, credential, request, None, None).await
}

pub(super) fn intent() -> Operation {
    Operation::FilmAdd {
        tmdb_id: 42,
        root_folder_id: 1,
        quality_profile_id: 2,
        monitored: true,
    }
}

pub(super) fn settings() -> GatewaySettings {
    GatewaySettings {
        enabled: true,
        mcp_enabled: true,
        keys: vec![GatewayKey {
            id: "assistant".into(),
            label: "Test".into(),
            token_sha256: digest_token("test-only"),
            scopes: vec!["mcp".into(), "execute_radarr_add".into()],
            created_at: 1,
            revoked: false,
        }],
    }
}

#[tokio::test]
async fn persisted_challenge_discard_is_single_use_across_concurrent_requests() {
    let dir = std::env::temp_dir().join(format!("vision-challenge-{:016x}", OsRng.next_u64()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let gateway = GatewayState::new(dir.join("gateway.json"), settings());
    let origin = GrantedOrigin("assistant".into());
    let credential = GrantedCredential::for_test("test-only");
    let prepared = change(
        &gateway,
        &origin,
        &credential,
        Request::Prepare { intent: intent() },
    )
    .await
    .unwrap();
    let id = prepared["confirmation_id"].as_str().unwrap().to_owned();
    assert_eq!(prepared["execution_available"], false);
    assert_eq!(prepared["human_approval_verified"], false);
    assert!(valid_id(&id));
    let gateway = GatewayState::new(dir.join("gateway.json"), settings());
    let discard = || Request::Discard {
        confirmation_id: id.clone(),
        intent: intent(),
    };
    let other = GrantedOrigin("another-assistant".into());
    assert!(change(&gateway, &other, &credential, discard())
        .await
        .is_err());
    let rotated = GrantedCredential::for_test("rotated");
    assert!(change(&gateway, &origin, &rotated, discard())
        .await
        .is_err());
    let (a, b) = tokio::join!(
        change(&gateway, &origin, &credential, discard()),
        change(&gateway, &origin, &credential, discard())
    );
    assert_ne!(a.is_ok(), b.is_ok());
    let gateway = GatewayState::new(dir.join("gateway.json"), settings());
    assert!(change(&gateway, &origin, &credential, discard())
        .await
        .is_err());
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn stale_scope_and_corrupt_records_fail_closed() {
    let dir = std::env::temp_dir().join(format!("vision-challenge-{:016x}", OsRng.next_u64()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let gateway = GatewayState::new(dir.join("gateway.json"), settings());
    let origin = GrantedOrigin("assistant".into());
    let credential = GrantedCredential::for_test("test-only");
    let prepare = || Request::Prepare { intent: intent() };
    gateway.settings.write().await.keys[0].scopes = vec!["mcp".into()];
    assert!(change(&gateway, &origin, &credential, prepare())
        .await
        .is_err());
    *gateway.settings.write().await = settings();
    let prepared = change(&gateway, &origin, &credential, prepare())
        .await
        .unwrap();
    let id = prepared["confirmation_id"].as_str().unwrap().to_owned();
    let file = JsonFile::<Vec<Record>>::new(dir.join("gateway-confirmations.json"));
    let mut records = file.load_or_default().await.unwrap();
    records[0].intent = Operation::FilmAdd {
        tmdb_id: 43,
        root_folder_id: 1,
        quality_profile_id: 2,
        monitored: true,
    };
    file.save(&records).await.unwrap();
    let tampered = Request::Discard {
        confirmation_id: id,
        intent: records[0].intent.clone(),
    };
    assert!(change(&gateway, &origin, &credential, tampered)
        .await
        .is_err());
    tokio::fs::write(dir.join("gateway-confirmations.json"), b"{bad")
        .await
        .unwrap();
    assert!(change(&gateway, &origin, &credential, prepare())
        .await
        .is_err());
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn signed_challenge_rejects_modified_intent_time_and_credential() {
    let origin = GrantedOrigin("assistant".into());
    let credential = GrantedCredential::for_test("test-only");
    let mut record = Record {
        id: "a".repeat(32),
        origin: origin.0.clone(),
        intent: intent(),
        provider_evidence: None,
        installation_binding: None,
        created_at: 100,
        expires_at: 400,
        mac: Vec::new(),
    };
    record.mac = credential
        .confirmation_mac(&record.signed_bytes().unwrap())
        .unwrap();
    assert!(record.matches(&origin, &credential, &intent(), 399));
    assert!(!record.matches(&origin, &credential, &intent(), 400));
    assert!(!record.matches(&origin, &credential, &intent(), 99));
    assert!(!record.matches(
        &origin,
        &GrantedCredential::for_test("other"),
        &intent(),
        101
    ));
    record.created_at = 101;
    record.expires_at = 401;
    assert!(!record.matches(&origin, &credential, &intent(), 102));
}

#[test]
fn preparation_schema_and_parser_reject_claimed_approval_and_allow_destination_zero() {
    let mut value = json!({"action":"prepare","intent":{"operation":"movie_request",
        "tmdb_id":42,"account_id":1,"destination_id":0,"root_folder":"/media/movies","is_4k":false}});
    let Request::Prepare { intent } = serde_json::from_value(value.clone()).unwrap() else {
        panic!("expected preparation");
    };
    assert!(intent.valid());
    value["human_approval_verified"] = json!(true);
    assert!(serde_json::from_value::<Request>(value).is_err());
    assert!(serde_json::from_value::<Request>(json!({"action":"status",
        "confirmation_id":"a".repeat(32),"assistant_attests_user_confirmation":true}))
    .is_err());
    assert_eq!(
        schema()["properties"]["intent"]["oneOf"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
}

#[test]
fn provider_evidence_is_part_of_the_signed_challenge() {
    let origin = GrantedOrigin("assistant".into());
    let credential = GrantedCredential::for_test("test-only");
    let mut record = Record {
        id: "a".repeat(32),
        origin: origin.0.clone(),
        intent: intent(),
        provider_evidence: Some(Evidence::Arr(approvals::ArrEvidence {
            title: "Verified movie".into(),
            root_folder: "/media/movies".into(),
            quality_profile: "HD".into(),
        })),
        installation_binding: None,
        created_at: 100,
        expires_at: 400,
        mac: Vec::new(),
    };
    record.mac = credential
        .confirmation_mac(&record.signed_bytes().unwrap())
        .unwrap();
    assert!(record.matches(&origin, &credential, &intent(), 101));
    let Some(Evidence::Arr(evidence)) = record.provider_evidence.as_mut() else {
        panic!("expected ARR evidence");
    };
    evidence.root_folder = "/other".into();
    assert!(!record.matches(&origin, &credential, &intent(), 101));
}

#[path = "operation_provider_flow_tests.rs"]
mod provider_flow;

#[test]
fn restored_challenges_never_authorize_other_media_or_operations() {
    let origin = GrantedOrigin("assistant".into());
    let credential = GrantedCredential::for_test("test-only");
    let intents = [
        intent(),
        serde_json::from_value(json!({"operation":"series_add","tvdb_id":42,
            "root_folder_id":1,"quality_profile_id":2,"series_type":"anime","seasons":[1]}))
        .unwrap(),
        serde_json::from_value(json!({"operation":"artist_add",
            "musicbrainz_id":"12345678-1234-1234-1234-123456789abc",
            "root_folder_id":1,"quality_profile_id":2,"metadata_profile_id":3}))
        .unwrap(),
        serde_json::from_value(json!({"operation":"movie_request","tmdb_id":42,
            "account_id":1,"destination_id":2,"root_folder":"/media/movies","is_4k":false}))
        .unwrap(),
    ];
    for target in &intents {
        let mut record = Record {
            id: "b".repeat(32),
            origin: origin.0.clone(),
            intent: target.clone(),
            provider_evidence: None,
            installation_binding: None,
            created_at: 100,
            expires_at: 100 + LIFETIME,
            mac: Vec::new(),
        };
        record.mac = credential
            .confirmation_mac(&record.signed_bytes().unwrap())
            .unwrap();
        let data = serde_json::to_vec(&record).unwrap();
        let stored: Record = serde_json::from_slice(&data).unwrap();
        for candidate in &intents {
            assert_eq!(
                stored.matches(&origin, &credential, candidate, 101),
                target == candidate
            );
        }
        assert!(!stored.matches(&origin, &credential, target, stored.expires_at));
    }
}

#[test]
fn legacy_controls_decode_without_invalidating_other_confirmations() {
    let origin = GrantedOrigin("assistant".into());
    let credential = GrantedCredential::for_test("test-only");
    let control = serde_json::from_value(json!({
        "operation":"container_control","action":"restart","environment_id":2,
        "container_id":"a".repeat(64)
    }))
    .unwrap();
    let mut records = Vec::new();
    for (number, operation) in [control, intent()].into_iter().enumerate() {
        let mut record = Record {
            id: format!("{number:032x}"),
            origin: origin.0.clone(),
            intent: operation,
            provider_evidence: None,
            installation_binding: None,
            created_at: 100,
            expires_at: 100 + LIFETIME,
            mac: Vec::new(),
        };
        record.mac = credential
            .confirmation_mac(&record.signed_bytes().unwrap())
            .unwrap();
        records.push(record);
    }
    let bytes = serde_json::to_vec(&records).unwrap();
    let restored: Vec<Record> = serde_json::from_slice(&bytes).unwrap();
    validate_records(&restored).unwrap();
    assert!(restored[0].intent.delegation_scope().is_none());
    assert!(restored[1].matches(&origin, &credential, &intent(), 101));
}

#[tokio::test]
async fn release_prepare_rechecks_all_scopes_before_persisting_evidence() {
    let dir = std::env::temp_dir().join(format!("vision-grant-{:016x}", OsRng.next_u64()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let mut config = settings();
    config.keys[0].scopes = vec![
        "mcp".into(),
        "libraries".into(),
        "execute_arr_grab".into(),
        "execute_arr_override".into(),
    ];
    let gateway = GatewayState::new(dir.join("gateway.json"), config.clone());
    let origin = GrantedOrigin("assistant".into());
    let credential = GrantedCredential::for_test("test-only");
    let intent: Operation = serde_json::from_value(json!({
        "operation":"release_grab","accept_profile_score":true,
        "selection":{"source":"sonarr","seriesId":7,"episodeId":8,
            "selectionRef":"a".repeat(64)}
    }))
    .unwrap();
    for removed in ["libraries", "execute_arr_override"] {
        let mut changed = config.clone();
        changed.keys[0].scopes.retain(|scope| scope != removed);
        *gateway.settings.write().await = changed;
        let (status, Json(body)) = change_with_evidence(
            &gateway,
            &origin,
            &credential,
            Request::Prepare {
                intent: intent.clone(),
            },
            Some(Evidence::Release(json!({"overrideEligible":true}))),
            Some(vec![1; 32]),
        )
        .await
        .unwrap_err();
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["arrFailure"], "permissionDenied");
        assert_eq!(body["retryAllowed"], false);
        assert!(grab::file(&gateway)
            .load_or_default()
            .await
            .unwrap()
            .is_empty());
    }
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
