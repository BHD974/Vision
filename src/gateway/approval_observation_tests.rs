use super::*;

fn item() -> Proposal {
    serde_json::from_value(json!({
        "id":"test","origin":"assistant","createdAt":1,"expiresAt":100,
        "status":"approved","decidedAt":2,"executionAttemptedAt":3,
        "input":{"kind":"film_add","title":"Demo","justification":"Test",
            "consequences":"Review","target":{"source":"tmdb","mediaType":"movie","externalId":42}}
    }))
    .unwrap()
}

#[test]
fn catalog_matches_identity_and_receipt_without_claiming_causation() {
    let row = json!({"id":7,"tmdbId":42,"path":"private"});
    let check = |rows: &[Value], receipt| catalog(rows, "tmdbId", &json!(42), receipt);
    assert_eq!(check(&[], None), Observation::NotObserved);
    assert_eq!(
        check(std::slice::from_ref(&row), None),
        Observation::Observed
    );
    assert_eq!(
        check(std::slice::from_ref(&row), Some(7)),
        Observation::Observed
    );
    assert_eq!(
        check(std::slice::from_ref(&row), Some(8)),
        Observation::Ambiguous
    );
    assert_eq!(check(&[row.clone(), row], None), Observation::Ambiguous);
    assert_eq!(
        check(&[json!({"id":7,"tmdbId":9})], Some(7)),
        Observation::Ambiguous
    );
    assert_eq!(
        check(&[json!({"id":7,"tmdbId":"42"})], None),
        Observation::Unverified
    );
}

#[test]
fn request_and_transfer_require_exact_identity() {
    let mut item = item();
    item.input.kind = ProposalKind::SeerrRequest;
    item.input.target.as_mut().unwrap().media_type = "series".into();
    item.input.seasons = Some(vec![1, 3]);
    let row = json!({"id":8,"type":"tv","is4k":false,"media":{"tmdbId":42},
        "seasons":[{"seasonNumber":3},{"seasonNumber":1}]});
    assert!(seerr_request(&item, &row));
    let mut wrong = row;
    wrong["seasons"][0]["seasonNumber"] = json!(2);
    assert!(!seerr_request(&item, &wrong));
    let key = crate::manual_grab::transfer_ref("a", "sample", Some(42), None).unwrap();
    let data = json!({"records":[{"movieId":42,"downloadId":"sample"}]});
    assert_eq!(
        queue(&data, "a", &key, Some(42), None),
        Observation::Observed
    );
    assert_eq!(
        queue(&data, "b", &key, Some(42), None),
        Observation::NotObserved
    );
    assert_eq!(
        queue(&data, "a", &key, Some(43), None),
        Observation::NotObserved
    );
}

#[tokio::test]
async fn readback_does_not_change_unknown_attempt_or_expose_raw_provider_data() {
    let dir = std::env::temp_dir().join(format!("vision-observation-{}", OsRng.next_u64()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let original = item();
    file(&c).save(&vec![original.clone()]).await.unwrap();
    let router = Router::new().route(
        "/api/v3/movie",
        get(|| async { Json(json!([{"id":7,"tmdbId":42,"path":"private"}])) }),
    );
    let (url, task) = crate::router_tests::test_server(router).await;
    *c.settings.write().await = Some(crate::models::RadarrSettings {
        url,
        api_key: "test-only".into(),
    });
    let Json(result) = inspect(State(c.clone()), Path("test".into()))
        .await
        .unwrap();
    assert_eq!(result["observation"], "observed");
    assert_eq!(result["execution"]["state"], "outcome_unknown");
    assert_eq!(result["causationVerified"], false);
    assert_eq!(result["retryAllowed"], false);
    assert!(!result.to_string().contains("private"));
    assert_eq!(file(&c).load_or_default().await.unwrap(), vec![original]);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn administrator_review_requires_fresh_matching_evidence_and_survives_restart() {
    let dir = std::env::temp_dir().join(format!("vision-review-{}", OsRng.next_u64()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let mut original = item();
    original.origin = "key-1".into();
    file(&c).save(&vec![original.clone()]).await.unwrap();
    let router = Router::new().route(
        "/api/v3/movie",
        get(|| async { Json(json!([{"id":7,"tmdbId":42}])) }),
    );
    let (url, task) = crate::router_tests::test_server(router).await;
    let config = crate::models::RadarrSettings {
        url,
        api_key: "test-only".into(),
    };
    *c.settings.write().await = Some(config.clone());
    let reference = review::reference(&original, &config);
    let confirmation = |expected: &str, confirmed| {
        serde_json::from_value(json!({"confirmed":confirmed,
            "reviewRef":reference,"expected":expected}))
        .unwrap()
    };
    for invalid in [
        confirmation("not_observed", true),
        confirmation("observed", false),
    ] {
        assert!(inspect_inner(&c, "test", Some(invalid)).await.is_err());
    }
    assert!(review::load_reviews(&c).await.unwrap().is_empty());
    let Json(result) = inspect_inner(&c, "test", Some(confirmation("observed", true)))
        .await
        .unwrap();
    assert_eq!(result["administratorReview"]["source"], "vision_session");
    assert_eq!(result["administratorReview"]["retryAllowed"], false);
    assert_eq!(result["execution"]["state"], "outcome_unknown");
    assert_eq!(
        file(&c).load_or_default().await.unwrap(),
        vec![original.clone()]
    );
    let restored = crate::router_tests::test_state(&dir);
    *restored.gateway.settings.write().await = origin_tests::settings(true, false, vec!["propose"]);
    let status = status_for_origin(&restored, "key-1", "test").await.unwrap();
    assert_eq!(status["administratorReview"], result["administratorReview"]);
    assert!(status_for_origin(&restored, "other", "test").await.is_err());
    let Json(inbox) = list(State(restored.clone())).await.unwrap();
    assert_eq!(
        inbox["tracking"]["test"]["administratorReview"],
        result["administratorReview"]
    );
    let _ = record_receipt(&restored, "test", 3, 7).await.unwrap();
    let status = status_for_origin(&restored, "key-1", "test").await.unwrap();
    assert!(status["administratorReview"].is_null());
    assert_eq!(status["execution"]["state"], "submitted");
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn import_history_requires_exact_transfer_and_media() {
    let key = crate::manual_grab::transfer_ref("a", "sample", Some(42), None).unwrap();
    let data = json!({"records":[{"id":1,"movieId":42,"downloadId":"sample",
        "eventType":"downloadFolderImported"}]});
    let observe = |rows: &Value| import_history(rows, "a", &key, Some(42), None);
    assert_eq!(observe(&data), Observation::ImportObserved);
    let mut wrong = data.clone();
    wrong["records"][0]["movieId"] = json!(43);
    assert_eq!(observe(&wrong), Observation::NotObserved);
    wrong = data.clone();
    wrong["records"][0]["eventType"] = json!("grabbed");
    assert_eq!(observe(&wrong), Observation::NotObserved);
    wrong = data.clone();
    wrong["records"][0]["downloadId"] = json!("different");
    assert_eq!(observe(&wrong), Observation::NotObserved);
    let row = data["records"][0].clone();
    assert_eq!(
        observe(&json!({"records":[row.clone(),row]})),
        Observation::Ambiguous
    );
}

#[test]
fn seerr_without_receipt_can_only_observe_current_matching_requests() {
    let mut item = item();
    item.input.kind = ProposalKind::SeerrRequest;
    let row = json!({"id":8,"type":"movie","is4k":true,"media":{"tmdbId":42}});
    let observe = |rows: Value| request_page(&item, &json!({"results":rows}));
    assert_eq!(observe(json!([])), Observation::Unverified);
    assert_eq!(observe(json!([row.clone()])), Observation::Observed);
    let mut wrong = row.clone();
    wrong["media"]["tmdbId"] = json!(43);
    assert_eq!(observe(json!([wrong])), Observation::Unverified);
    assert_eq!(observe(json!([row.clone(), row])), Observation::Ambiguous);
}
