use super::*;

#[tokio::test]
async fn delayed_receipt_preserves_independent_decision_and_rejects_replay() {
    let dir = std::env::temp_dir().join(format!("vision-receipt-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let mut dispatched = record("first", ProposalStatus::Approved);
    dispatched.decided_at = Some(2);
    dispatched.execution_attempted_at = Some(3);
    dispatched.expires_at = u64::MAX;
    let mut other = record("other", ProposalStatus::Pending);
    other.expires_at = u64::MAX;
    other.origin = "another".into();
    file(&c).save(&vec![dispatched, other]).await.unwrap();

    let refusal = Decision {
        status: ProposalStatus::Refused,
    };
    let _ = decide(State(c.clone()), Path("other".into()), Json(refusal))
        .await
        .unwrap();
    assert!(record_receipt(&c, "first", 4, 17).await.is_err());
    let Json(response) = record_receipt(&c, "first", 3, 18).await.unwrap();
    assert_eq!(response["execution"]["state"], "submitted");
    assert!(record_receipt(&c, "first", 3, 19).await.is_err());

    let restored = crate::router_tests::test_state(&dir);
    let now = crate::security::session::now();
    let records = load(&restored, now).await.unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].execution_request_id, Some(18));
    assert_eq!(records[0].execution_attempted_at, Some(3));
    assert_eq!(records[0].decided_at, Some(2));
    assert_eq!(records[1].origin, "another");
    assert_eq!(records[1].status, ProposalStatus::Refused);
    let Json(inbox) = list(State(restored.clone())).await.unwrap();
    assert_eq!(
        inbox["tracking"]["first"]["execution"]["state"],
        "submitted"
    );
    assert_eq!(
        inbox["tracking"]["other"]["execution"]["reviewPhase"],
        "refused"
    );
    assert_eq!(inbox["tracking"]["other"]["nextStep"], "closed");
    assert!(records[1].decided_at.is_some());
    assert!(records[1].execution_attempted_at.is_none());
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn delegated_reservations_compete_in_the_shared_ledger() {
    let dir = std::env::temp_dir().join(format!("vision-delegated-{}", OsRng.next_u64()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let mut settings = origin_tests::settings(true, false, vec!["mcp", "execute_radarr_add"]);
    settings.mcp_enabled = true;
    let mut other = settings.keys[0].clone();
    other.id = "key-2".into();
    other.token_sha256 = digest_token("another-test-token");
    settings.keys.push(other);
    *c.gateway.settings.write().await = settings.clone();
    let service = crate::models::RadarrSettings {
        url: "http://127.0.0.1:12345".into(),
        api_key: "test-service-token".into(),
    };
    *c.settings.write().await = Some(service.clone());
    let now = crate::security::session::now();
    let mut first = record("first", ProposalStatus::Attested);
    first.created_at = now;
    first.expires_at = now + 300;
    first.origin = "key-1".into();
    first.input.target = Some(ProposalTarget {
        media_type: "movie".into(),
        external_id: 42,
        source: "tmdb".into(),
    });
    let mut second = first.clone();
    second.id = "second".into();
    second.origin = "key-2".into();
    let origin_a = GrantedOrigin("key-1".into());
    let origin_b = GrantedOrigin("key-2".into());
    let credential_a = crate::gateway::auth::GrantedCredential::for_test("test-only-token");
    let credential_b = crate::gateway::auth::GrantedCredential::for_test("another-test-token");
    let (a, b) = tokio::join!(
        reserve_delegated(&c, &origin_a, &credential_a, first.clone(), &service),
        reserve_delegated(&c, &origin_b, &credential_b, second.clone(), &service)
    );
    assert_ne!(a.is_ok(), b.is_ok());
    let restored = crate::router_tests::test_state(&dir);
    *restored.gateway.settings.write().await = settings;
    *restored.settings.write().await = Some(service.clone());
    let records = load(&restored, now).await.unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(execution_state(&records[0])["state"], "outcome_unknown");
    assert!(execution_state(&records[0])["humanDecision"].is_null());
    assert_eq!(
        execution_state(&records[0])["humanAuthorizationSource"],
        "none"
    );
    assert!(
        reserve_delegated(&restored, &origin_b, &credential_b, second, &service)
            .await
            .is_err()
    );
    first.id = "different".into();
    first.input.target.as_mut().unwrap().external_id = 43;
    restored.gateway.settings.write().await.keys[0].revoked = true;
    assert!(
        reserve_delegated(&restored, &origin_a, &credential_a, first, &service)
            .await
            .is_err()
    );
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn changed_provider_configuration_never_reserves_a_delegated_attempt() {
    let dir = std::env::temp_dir().join(format!("vision-config-{}", OsRng.next_u64()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let mut settings = origin_tests::settings(
        true,
        false,
        vec![
            "mcp",
            "execute_radarr_add",
            "execute_sonarr_add",
            "execute_lidarr_add",
            "execute_seerr_request",
        ],
    );
    settings.mcp_enabled = true;
    *c.gateway.settings.write().await = settings;
    let origin = GrantedOrigin("key-1".into());
    let credential = crate::gateway::auth::GrantedCredential::for_test("test-only-token");
    let expected = crate::models::RadarrSettings {
        url: "http://127.0.0.1:12345".into(),
        api_key: "original-test-token".into(),
    };
    let now = crate::security::session::now();
    for (kind, store) in [
        (ProposalKind::FilmAdd, &c.settings),
        (ProposalKind::SeriesAdd, &c.sonarr),
        (ProposalKind::LidarrArtist, &c.lidarr),
        (ProposalKind::SeerrRequest, &c.seerr),
    ] {
        let mut item = record("drift", ProposalStatus::Attested);
        item.origin = origin.0.clone();
        item.input.kind = kind;
        item.input.target = Some(ProposalTarget {
            media_type: "movie".into(),
            external_id: 42,
            source: "tmdb".into(),
        });
        item.created_at = now;
        item.expires_at = now + 300;
        for changed in [
            None,
            Some(crate::models::RadarrSettings {
                url: "http://127.0.0.1:12346".into(),
                api_key: expected.api_key.clone(),
            }),
            Some(crate::models::RadarrSettings {
                url: expected.url.clone(),
                api_key: "rotated-test-token".into(),
            }),
        ] {
            *store.write().await = changed;
            let result = reserve_delegated(&c, &origin, &credential, item.clone(), &expected)
                .await
                .unwrap_err();
            assert_eq!(result.0, StatusCode::CONFLICT);
            assert!(load(&c, now).await.unwrap().is_empty());
        }
    }
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
