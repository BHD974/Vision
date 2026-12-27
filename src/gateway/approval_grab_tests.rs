use super::*;
use axum::Router;
use std::sync::atomic::{AtomicUsize, Ordering};

async fn exercise(forced: bool, episode: bool) {
    exercise_candidate(forced, episode, false, None, Fault::None).await;
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    Refuse,
    Before,
    After,
    TimeoutBefore,
    TimeoutAfter,
}

async fn exercise_candidate(
    forced: bool,
    episode: bool,
    unnamed: bool,
    disk_reason: Option<&str>,
    fault: Fault,
) {
    let provider_refuses = fault == Fault::Refuse;
    let reached = Arc::new(tokio::sync::Notify::new());
    let reading = reached.clone();
    let writing = reached.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let queued = calls.clone();
    let mut row = json!({"title":"Demo","quality":{"quality":{"name":"HD"}},"size":128,
        "movieId":7,"guid":"private-guid","indexerId":8,"approved":!forced,"rejected":forced,
        "downloadAllowed":true,"temporarilyRejected":false,"customFormatScore":-2,
        "rejections":[],"seeders":4});
    if episode {
        row.as_object_mut().unwrap().remove("movieId");
        row["mappedSeriesId"] = json!(7);
        row["mappedEpisodeInfo"] = json!([{"id":8,"seasonNumber":1,"episodeNumber":2}]);
        row["seasonNumbers"] = json!([1]);
        row["episodeNumbers"] = json!([2]);
        row["mappedEpisodeNumbers"] = json!([2]);
    }
    if disk_reason.is_some() {
        row["shouldOverride"] = if episode { Value::Null } else { json!(false) };
    }
    if forced {
        let reason = if let Some(reason) = disk_reason {
            reason
        } else if episode {
            "Custom Formats Demo have score -2 below Series profile minimum 5"
        } else if !unnamed {
            "Custom Formats Demo have score -2 below Movie's profile minimum 5"
        } else {
            "Custom Formats have score -2 below Movie's profile minimum 5"
        };
        row["rejections"] = json!([reason]);
    }
    let fixture = Arc::new(std::sync::Mutex::new(row.clone()));
    let provider_fixture = fixture.clone();
    let read_release = move || async move {
        let value = provider_fixture.lock().unwrap().clone();
        if value.is_null() && fault.before() {
            reading.notify_one();
            std::future::pending::<()>().await;
        }
        Json(json!([value]))
    };
    let app = Router::new()
        .route(
            "/api/v3/movie/7",
            get(|| async {
                Json(json!({"id":7,"title":"Example Movie","hasFile":true,"movieFileId":43}))
            }),
        )
        .route(
            "/api/v3/series/7",
            get(|| async { Json(json!({"id":7,"title":"Example Series"})) }),
        )
        .route(
            "/api/v3/episode/8",
            get(|| async {
                Json(json!({"id":8,"seriesId":7,"seasonNumber":1,
                    "hasFile":true,"episodeFileId":43,"title":"Example Episode","episodeNumber":2}))
            }),
        )
        .route(
            "/api/v3/history",
            get(|| async {
                let rows = json!([{"id":10,"seriesId":7,"episodeId":8,
                    "eventType":"downloadFolderImported","downloadId":"private-transfer"}]);
                Json(json!({"records":rows}))
            }),
        )
        .route(
            "/api/v3/release",
            get(read_release).post(move |Json(body): Json<Value>| async move {
                assert_eq!(body["guid"], "private-guid");
                assert_eq!(body["rejected"], forced);
                assert!(body.get("selectionRef").is_none());
                count.fetch_add(1, Ordering::SeqCst);
                if matches!(fault, Fault::After | Fault::TimeoutAfter) {
                    writing.notify_one();
                    std::future::pending::<()>().await;
                }
                if provider_refuses {
                    (StatusCode::CONFLICT, Json(json!({"error":"Rejected"})))
                } else {
                    (
                        StatusCode::OK,
                        Json(json!({"downloadId":"private-transfer"})),
                    )
                }
            }),
        )
        .route(
            "/api/v3/queue",
            get(move || async move {
                if episode || queued.load(Ordering::SeqCst) == 0 {
                    return Json(json!({"totalRecords":0,"records":[]}));
                }
                let records = json!([{"movieId":7,"downloadId":"private-transfer"}]);
                Json(json!({"totalRecords":1,"records":records}))
            }),
        );
    let (url, server) = crate::router_tests::test_server(app).await;
    let dir = std::env::temp_dir().join(format!("grab-delegated-{}", OsRng.next_u64()));
    std::fs::create_dir(&dir).unwrap();
    let c = crate::router_tests::test_state(&dir);
    let config = RadarrSettings {
        url,
        api_key: "example".into(),
    };
    let source = if episode { "sonarr" } else { "radarr" };
    let child = if episode { 8 } else { 0 };
    let scope = release_review::scope("key-1", source, 7, child, &config);
    row["quality"] = json!("HD");
    row["comparisonEligible"] = json!(true);
    row["grabAvailable"] = json!(!forced);
    let key = mcp::candidate_reference(&scope, &row).unwrap();
    let selection = if episode {
        *c.sonarr.write().await = Some(config);
        json!({"source":source,"seriesId":7,"episodeId":8,"selectionRef":key})
    } else {
        *c.settings.write().await = Some(config);
        json!({"source":source,"movieId":7,"selectionRef":key})
    };
    let scopes = vec!["mcp", "libraries", "execute_arr_grab"];
    let mut settings = origin_tests::settings(true, false, scopes);
    settings.mcp_enabled = true;
    *c.gateway.settings.write().await = settings.clone();
    let origin = GrantedOrigin("key-1".into());
    let credential = GrantedCredential::for_test("test-only-token");
    let run = |args| operation_confirmation::handle(&c, &origin, &credential, args);
    let intent = json!({"operation":"release_grab","accept_profile_score":forced,
        "selection":selection});
    let prepare = json!({"action":"prepare","intent":intent});
    if forced {
        let (status, Json(body)) = run(prepare.clone()).await.unwrap_err();
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["arrFailure"], "permissionDenied");
        assert_eq!(body["retryAllowed"], false);
        settings.keys[0].scopes.push("execute_arr_override".into());
        *c.gateway.settings.write().await = settings.clone();
    }
    if forced {
        let mut mismatch = prepare.clone();
        mismatch["intent"]["accept_profile_score"] = json!(false);
        let (_, Json(body)) = run(mismatch).await.unwrap_err();
        assert_eq!(body["arrFailure"], "consentMismatch");
    }
    let mut stale = prepare.clone();
    stale["intent"]["selection"]["selectionRef"] = json!("a".repeat(64));
    let (_, Json(body)) = run(stale).await.unwrap_err();
    assert_eq!(body["arrFailure"], "selectionChanged");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let ready = run(prepare.clone()).await.unwrap();
    assert!(!ready.to_string().contains("private-guid"));
    assert_eq!(ready["execution_available"], true);
    let evidence = &ready["provider_evidence"]["selection"];
    if episode {
        assert_eq!(evidence["mediaTarget"]["seriesId"], 7);
        assert_eq!(evidence["mediaTarget"]["seriesTitle"], "Example Series");
        assert_eq!(evidence["mediaTarget"]["episodeId"], 8);
        assert_eq!(evidence["mediaTarget"]["episodeTitle"], "Example Episode");
    } else {
        assert_eq!(evidence["mediaTarget"]["movieId"], 7);
        assert_eq!(evidence["mediaTarget"]["title"], "Example Movie");
    }
    if forced {
        let expected = if disk_reason.is_some() {
            row["rejections"].clone()
        } else {
            json!(["Custom Format score -2 is below minimum 5"])
        };
        assert_eq!(evidence["overrideReasons"], expected);
        assert_eq!(evidence["overrideEligible"], true);
        assert_eq!(evidence["grabAvailable"], false);
    } else {
        assert!(evidence.get("overrideReasons").is_none());
    }
    let id = &ready["confirmation_id"];
    let send = json!({"action":"confirm","confirmation_id":id,"intent":intent,
        "assistant_attests_user_confirmation":true});
    let mut changed = send.clone();
    changed["intent"]["accept_profile_score"] = json!(!forced);
    assert!(run(changed).await.is_err());
    c.gateway.settings.write().await.keys[0].revoked = true;
    assert!(run(send.clone()).await.is_err());
    *c.gateway.settings.write().await = settings;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    if fault.interrupts() {
        if fault.before() {
            fixture.lock().unwrap().take();
        }
        let confirm = run(send.clone());
        fault.interrupt(confirm, reached).await;
        let restored = crate::router_tests::test_state(&dir);
        *restored.gateway.settings.write().await = c.gateway.settings.read().await.clone();
        *restored.settings.write().await = c.settings.read().await.clone();
        *restored.sonarr.write().await = c.sonarr.read().await.clone();
        recovery::verify(&restored, send, &origin, &credential, fault, &calls).await;
        server.abort();
        std::fs::remove_dir_all(dir).unwrap();
        return;
    }
    if forced && !provider_refuses {
        for mutation in [
            json!({"customFormatScore":-3}),
            json!({"rejections":["Existing file on disk has a equal or higher Custom Format score: 9"]}),
            json!({"rejections":["Blocklist"]}),
            json!({"downloadAllowed":false}),
            json!({"guid":"changed-guid"}),
            if episode {
                json!({"mappedSeriesId":99})
            } else {
                json!({"movieId":99})
            },
            if episode {
                json!({"seasonNumbers":[9]})
            } else {
                json!({"movieId":98})
            },
            if episode {
                json!({"episodeNumbers":[9]})
            } else {
                json!({"movieId":97})
            },
            if episode {
                json!({"mappedEpisodeNumbers":[9]})
            } else {
                json!({"movieId":96})
            },
            json!({"temporarilyRejected":true}),
            json!({"shouldOverride":true}),
            json!({"shouldOverride":"false"}),
            json!({"rejections":["Unknown rule"]}),
            json!({"rejections":[row["rejections"][0],"Blocklist"]}),
        ] {
            let prepared = run(prepare.clone()).await.unwrap();
            let attempt = json!({"action":"confirm","confirmation_id":prepared["confirmation_id"],
                "intent":intent,"assistant_attests_user_confirmation":true});
            let original = fixture.lock().unwrap().clone();
            {
                let mut changed = fixture.lock().unwrap();
                for (field, value) in mutation.as_object().unwrap() {
                    changed[field] = value.clone();
                }
            }
            assert!(run(attempt).await.is_err());
            assert_eq!(calls.load(Ordering::SeqCst), 0);
            *fixture.lock().unwrap() = original;
        }
        let prepared = run(prepare.clone()).await.unwrap();
        let attempt = json!({"action":"confirm","confirmation_id":prepared["confirmation_id"],
            "intent":intent,"assistant_attests_user_confirmation":true});
        let original = fixture.lock().unwrap().take();
        assert!(run(attempt).await.is_err());
        let query = json!({"action":"status","confirmation_id":prepared["confirmation_id"]});
        assert_eq!(run(query).await.unwrap()["status"], "refused");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        *fixture.lock().unwrap() = original;
    }
    let (a, b) = tokio::join!(run(send.clone()), run(send.clone()));
    if provider_refuses {
        assert!(a.is_err());
        assert!(b.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(run(send).await.is_err());
        let status = run(json!({"action":"status","confirmation_id":id}))
            .await
            .unwrap();
        assert_eq!(status["retryAllowed"], false);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        server.abort();
        std::fs::remove_dir_all(dir).unwrap();
        return;
    }
    assert_ne!(a.is_ok(), b.is_ok());
    let submitted = a.or(b).unwrap();
    if episode {
        assert!(submitted["execution"]["queueObserved"].is_null());
    } else {
        assert_eq!(submitted["execution"]["queueObserved"], true);
    }
    assert!(!submitted.to_string().contains("private-transfer"));
    assert!(run(send).await.is_err());
    let status = run(json!({"action":"status","confirmation_id":id}))
        .await
        .unwrap();
    if episode {
        assert_eq!(status["transferObservation"], "import_observed");
    } else {
        assert_eq!(status["transferObservation"], "observed");
    }
    assert_eq!(status["retryAllowed"], false);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    server.abort();
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn exact_grab_is_single_use_and_reuses_transfer_tracking() {
    exercise(false, false).await;
    exercise(false, true).await;
}

#[tokio::test]
async fn profile_override_requires_separate_permission_and_matching_consent() {
    exercise(true, false).await;
    exercise(true, true).await;
}

#[tokio::test]
async fn unnamed_minimum_is_revalidated_and_dispatched_once() {
    exercise_candidate(true, false, true, None, Fault::None).await;
}

#[tokio::test]
async fn disk_score_override_uses_exact_consent_and_single_dispatch_for_both_providers() {
    for reason in [
        "Existing file on disk has a equal or higher Custom Format score: 5",
        "Existing file on disk meets Custom Format cutoff: 5",
        "Existing file on disk has Custom Format score within Custom Format score increment: 5",
    ] {
        exercise_candidate(true, false, false, Some(reason), Fault::None).await;
        exercise_candidate(true, true, false, Some(reason), Fault::None).await;
    }
}

#[tokio::test]
async fn provider_refusal_never_retries_a_confirmed_override() {
    let reason = "Existing file on disk has a equal or higher Custom Format score: 5";
    exercise_candidate(true, false, false, Some(reason), Fault::Refuse).await;
    exercise_candidate(true, true, false, Some(reason), Fault::Refuse).await;
}

#[test]
fn incomplete_queue_and_changed_media_block_delegation() {
    let selection = Selection::Sonarr {
        series_id: 3,
        episode_id: 7,
        reference: "a".repeat(64),
    };
    assert!(!queue_clear(&json!({"records":[]}), &selection));
    let data = json!({"totalRecords":1,"records":[{"seriesId":3,"episodeId":7}]});
    assert!(!queue_clear(&data, &selection));
    let media = json!({"id":7,"seriesId":3,"hasFile":true,"episodeFileId":0});
    assert!(file_state(&media, &selection).is_err());
}

#[tokio::test]
async fn interrupted_before_dispatch_retains_status() {
    for episode in [false, true] {
        exercise_candidate(true, episode, false, None, Fault::Before).await;
    }
}

#[tokio::test]
async fn lost_provider_receipt_never_replays() {
    for episode in [false, true] {
        exercise_candidate(false, episode, false, None, Fault::After).await;
    }
}

#[path = "approval_grab_recovery_tests.rs"]
mod recovery;
