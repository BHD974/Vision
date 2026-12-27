use super::*;

#[test]
fn exact_date_range_handles_quven_and_empty_timestamps() {
    let args = parse(json!({
        "source":"quven",
        "after":"2026-12-01",
        "before":"2026-12-10",
        "kind":"movie",
        "query":"Alien"
    }))
    .unwrap();
    let page = json!({"items":[
        {"kind":"Movie","title":"Alien","endedUtc":"2026-12-01T10:00:00Z"},
        {"kind":"Movie","title":"Alien","endedUtc":"2026-12-11T10:00:00Z"},
        {"kind":"Movie","title":"Alien"},
        {"kind":"Episode","title":"Alien","endedUtc":"2026-12-04T10:00:00Z"}
    ]});
    let mut result = project(Source::Quven, &page, 0);
    filter_page(&mut result, &args);
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
}

#[test]
fn genre_filter_never_guesses_from_history_title() {
    let args = parse(json!({"source":"quven","genre":"Documentary"})).unwrap();
    let page = json!({"items":[
        {"kind":"Movie","title":"Crime Documentary","tmdbId":123}
    ]});
    let mut result = project(Source::Quven, &page, 0);
    filter_page(&mut result, &args);
    assert!(result["items"].as_array().unwrap().is_empty());
}

#[test]
fn history_excludes_viewers_and_does_not_invent_completion() {
    let page = json!({"items":[{"type":"episode","title":"Crime","user":"private",
        "accountId":123,"series":"Documentary"},{"type":"track","title":"Music"}]});
    let result = project(Source::Plex, &page, 0);
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    assert_eq!(result["items"][0]["completion"], "unknown");
    assert!(!result.to_string().contains("private"));
    assert_eq!(result["personalHistoryEstablished"], false);
}

#[test]
fn quven_preserves_explicit_completion_and_parent_identity() {
    let page = json!({"items":[{"kind":"Episode","title":"Episode","watchedToEnd":true,
        "series":{"title":"Crime","tvdbId":123},"viewer":{"name":"private"}}]});
    let result = project(Source::Quven, &page, 0);
    assert_eq!(result["items"][0]["completion"], "completed");
    assert_eq!(result["items"][0]["seriesTvdbId"], 123);
    assert!(!result.to_string().contains("private"));
}

#[test]
fn filtered_empty_page_preserves_next_page() {
    let args = parse(json!({"source":"plex","query":"Crime","kind":"episode"})).unwrap();
    let mut result = project(
        Source::Plex,
        &json!({"items":[{"type":"movie","title":"Other"}],"nextOffset":50}),
        0,
    );
    filter_page(&mut result, &args);
    assert_eq!(result["items"], json!([]));
    assert_eq!(result["nextPage"], 1);
    assert_eq!(result["absenceProvesUnwatched"], false);
}

#[test]
fn plex_unix_timestamp_date_filter_is_utc_based() {
    let args = parse(json!({"source":"plex","after":"1970-01-02",
        "before":"1970-01-02"}))
    .unwrap();
    let data = json!({"items":[
        {"type":"movie","title":"Before","viewedAt":86_399},
        {"type":"movie","title":"Match","viewedAt":86_400},
        {"type":"movie","title":"After","viewedAt":172_800},
        {"type":"movie","title":"Unknown"}
    ]});
    let mut result = project(Source::Plex, &data, 0);
    filter_page(&mut result, &args);
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    assert_eq!(result["items"][0]["title"], "Match");
}

#[test]
fn history_date_filter_rejects_unknown_timestamps() {
    let args = parse(json!({"source":"plex","after":"2026-12-01"})).unwrap();
    let page = json!({"items":[
        {"type":"movie","title":"Old","viewedAt":"2026-11-30T23:59:00Z"},
        {"type":"movie","title":"New","viewedAt":"2026-12-01T10:00:00Z"},
        {"type":"movie","title":"Unknown"}
    ]});
    let mut result = project(Source::Plex, &page, 0);
    filter_page(&mut result, &args);
    assert_eq!(result["items"].as_array().unwrap().len(), 1);
    assert_eq!(result["items"][0]["title"], "New");
}

#[test]
fn rejects_unknown_sources_and_excessive_pages() {
    assert!(parse(json!({"source":"plex","page":200001})).is_none());
    assert!(parse(json!({"source":"other"})).is_none());
    assert!(parse(json!({"source":"quven"})).is_some());
    assert!(parse(json!({"source":"quven","pages":5})).is_none());
    assert!(parse(json!({"source":"quven","pages":4})).is_some());
    assert!(parse(json!({"source":"quven","genre":" " })).is_none());
    assert!(parse(json!({"source":"plex","after":"2026-12-15","before":"2026-12-01"})).is_none());
    assert!(parse(json!({"source":"plex","after":"2026-13-01"})).is_none());
    assert!(parse(json!({"source":"plex","after":"2026-02-29"})).is_none());
    assert!(parse(json!({"source":"plex","after":"2024-02-29"})).is_some());
    assert!(parse(json!({"source":"plex","before":"2026-04-31"})).is_none());
}

#[test]
fn multiple_genres_require_all_verified_genres() {
    let args = parse(json!({"source":"plex","genres":["Crime","Documentary"]})).unwrap();
    assert!(history_match(
        &json!({"catalogue":{"genres":["Crime","Documentary"]}}),
        &args
    ));
    assert!(!history_match(
        &json!({"catalogue":{"genres":["Crime"]}}),
        &args
    ));
    assert!(!history_match(&json!({"title":"Crime Documentary"}), &args));
}

#[test]
fn translated_genres_still_require_all_terms() {
    let args = parse(json!({"source":"quven","genres":["Documentaire","Crime"]})).unwrap();
    let both = json!({"catalogue":{"genres":["Documentary","Crime"]}});
    let one = json!({"catalogue":{"genres":["Documentary"]}});
    assert!(history_match(&both, &args));
    assert!(!history_match(&one, &args));
    assert!(!history_match(&json!({}), &args));
}

#[test]
fn empty_source_page_preserves_explicit_continuation() {
    let result = project(Source::Plex, &json!({"items":[],"nextOffset":100}), 50);
    assert_eq!(result["items"], json!([]));
    assert_eq!(result["nextPage"], 2);
    assert_eq!(result["completeHistoryEstablished"], false);
}

#[test]
fn quven_missing_external_ids_preserves_event_without_guessing() {
    let result = project(
        Source::Quven,
        &json!({"items":[{"kind":"Episode","title":"Example","series":{"title":"Example series"},
            "endedUtc":"2026-01-01T10:00:00Z","watchedToEnd":false}]}),
        0,
    );
    let event = &result["items"][0];
    assert_eq!(event["title"], "Example");
    assert_eq!(event["seriesTitle"], "Example series");
    assert_eq!(event["completion"], "notMarkedComplete");
    for key in ["tmdbId", "tvdbId", "seriesTmdbId", "seriesTvdbId"] {
        assert!(event[key].is_null());
    }
    assert_eq!(result["completeHistoryEstablished"], false);
}

#[tokio::test]
async fn plex_filtered_page_and_failed_fetch_preserve_resume_position() {
    let dir = std::env::temp_dir().join(format!("history-pagination-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await.unwrap();
    let state = crate::router_tests::test_state(&dir);
    let identity = serde_json::from_value(json!({"plexAccountId":7})).unwrap();
    let _ = crate::gateway::personal_identity::save(State(state.clone()), Json(identity))
        .await
        .unwrap();
    let app = axum::Router::new().route(
        "/status/sessions/history/all",
        axum::routing::get(|axum::extract::RawQuery(query): axum::extract::RawQuery| async move {
            if query.unwrap_or_default().contains("X-Plex-Container-Start=0&") {
                let rows: Vec<_> = (0..50)
                    .map(|id| json!({"ratingKey":id.to_string(),"type":"movie","title":"Other account","accountID":8}))
                    .collect();
                (axum::http::StatusCode::OK, Json(json!({"MediaContainer":{"totalSize":51,"Metadata":rows}})))
            } else {
                (axum::http::StatusCode::BAD_GATEWAY, Json(json!({})))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    *state.plex.write().await = Some(crate::models::RadarrSettings {
        url: format!("http://{addr}"),
        api_key: "test-token".into(),
    });
    let args = parse(json!({"source":"plex","pages":2})).unwrap();
    let result = read_history(state.clone(), args).await;
    assert_eq!(result["items"], json!([]));
    assert_eq!(result["pagesRead"], 1);
    assert_eq!(result["nextPage"], 1);
    assert_eq!(result["interrupted"], true);
    assert_eq!(result["indexSaved"], true);
    let args = parse(json!({"source":"plex","resume":true})).unwrap();
    let resumed = read_history(state, args).await;
    assert_eq!(resumed["offset"], 50);
    assert_eq!(resumed["nextPage"], 1);
    assert_eq!(resumed["interrupted"], true);
    task.abort();
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn short_plex_page_with_more_events_is_not_terminal() {
    let mut page = json!({"items":[{}],"total":52,"nextOffset":null});
    assert!(!projection::valid_plex_page(&page, 50));
    page["nextOffset"] = json!(100);
    assert!(!projection::valid_plex_page(&page, 50));
    page["nextOffset"] = Value::Null;
    page["total"] = json!(51);
    assert!(projection::valid_plex_page(&page, 50));
}

#[test]
fn combined_filters_preserve_completion_evidence_and_reject_invalid_dates() {
    let args = parse(json!({
        "source":"quven","query":"example","genres":["Documentaire","Crime"],
        "after":"2024-02-28","before":"2024-03-01"
    }))
    .unwrap();
    let page = json!({"items":[
        {"kind":"Movie","watchedToEnd":true,"endedUtc":"2024-02-28T00:00:00Z"},
        {"kind":"Movie","watchedToEnd":false,"endedUtc":"2024-02-29T12:00:00Z"},
        {"kind":"Movie","endedUtc":"2024-03-01T23:59:59Z"},
        {"kind":"Movie","endedUtc":"2024-02-30T00:00:00Z"},
        {"kind":"Movie","endedUtc":"2024-02-29T25:00:00Z"},
        {"kind":"Movie"}
    ]});
    let mut result = project(Source::Quven, &page, 0);
    for row in result["items"].as_array_mut().unwrap() {
        row["catalogue"] = json!({"title":"Example","genres":["Documentary","Crime"]});
    }
    filter_page(&mut result, &args);
    let rows = result["items"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["completion"], "completed");
    assert_eq!(rows[1]["completion"], "notMarkedComplete");
    assert_eq!(rows[2]["completion"], "unknown");
    assert_eq!(result["absenceProvesUnwatched"], false);
}

#[tokio::test]
async fn history_permissions_are_independent_and_cannot_be_supplied_by_arguments() {
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    let invoke = |scope: &str, args: Value| {
        dispatch::dispatch(
            c.clone(),
            GrantedScopes(vec![scope.into()]),
            GrantedOrigin("test".into()),
            crate::gateway::auth::GrantedCredential::for_test("test-only"),
            json!({"method":"tools/call","params":{"name":"vision_watch_history",
                "arguments":args}}),
            json!(1),
        )
    };
    let args = json!({"source":"plex","enrich":true});
    let Json(denied) = invoke("libraries", args.clone()).await.unwrap();
    assert_eq!(denied["error"]["code"], -32602);
    let Json(denied) = invoke("personal_history", args).await.unwrap();
    assert_eq!(denied["error"]["message"], "Library permission required");
    let forged = json!({"source":"plex","libraries":true,"enrich":true});
    let Json(denied) = invoke("personal_history", forged).await.unwrap();
    assert_eq!(denied["error"]["code"], -32602);
}

#[test]
fn quven_resume_evidence_never_establishes_completion_or_watched_duration() {
    let page = json!({"items":[
        {"kind":"Movie","positionSeconds":30,"durationSeconds":90,"watchedToEnd":false},
        {"kind":"Movie","positionSeconds":90,"durationSeconds":90},
        {"kind":"Movie","positionSeconds":91,"durationSeconds":90},
        {"kind":"Movie","positionSeconds":0,"durationSeconds":0,"watchedToEnd":true},
        {"kind":"Movie","positionSeconds":-1,"durationSeconds":"90"},
        {"kind":"Movie","positionSeconds":15}
    ]});
    let result = project(Source::Quven, &page, 0);
    let rows = result["items"].as_array().unwrap();
    assert_eq!(rows[0]["resume"]["state"], "partialPosition");
    assert_eq!(rows[0]["resume"]["positionSeconds"], 30);
    assert_eq!(rows[0]["completion"], "notMarkedComplete");
    assert_eq!(rows[1]["resume"]["state"], "atEnd");
    assert_eq!(rows[1]["completion"], "unknown");
    assert_eq!(rows[2]["resume"]["state"], "inconsistent");
    assert_eq!(rows[3]["resume"]["state"], "atStart");
    assert!(rows[3]["resume"]["durationSeconds"].is_null());
    assert_eq!(rows[3]["completion"], "completed");
    assert_eq!(rows[4]["resume"]["state"], "unknown");
    assert_eq!(rows[5]["resume"]["state"], "positionOnly");
    assert!(rows
        .iter()
        .all(|row| row["resume"]["watchedDurationEstablished"] == false));
}

#[test]
fn plex_event_keys_are_fingerprinted_and_removed_from_public_projection() {
    let page = json!({"items":[
        {"type":"movie","title":"Example","historyId":"private-key-a"},
        {"type":"movie","title":"Example","historyId":"private-key-b"}
    ]});
    let mut result = project(Source::Plex, &page, 0);
    let rows = result["items"].as_array_mut().unwrap();
    assert_ne!(rows[0]["privateEventRef"], rows[1]["privateEventRef"]);
    assert!(!rows[0].to_string().contains("private-key-a"));
    projection::remove_private_event_refs(rows);
    assert!(rows.iter().all(|row| row.get("privateEventRef").is_none()));
}

#[test]
fn plex_page_cannot_continue_past_a_known_total() {
    let rows = vec![json!({}); 50];
    let page = json!({"items":rows,"total":50,"nextOffset":50});
    assert!(!projection::valid_plex_page(&page, 0));
    let page = json!({"items":[{}],"total":0,"nextOffset":null});
    assert!(!projection::valid_plex_page(&page, 0));
}

#[test]
fn explicit_genre_mode_preserves_default_and_never_guesses() {
    let rows = [
        json!({"catalogue":{"genres":["Crime","Drama"]}}),
        json!({"catalogue":{"genres":["Policier"]}}),
        json!({"catalogue":{"genres":["Drame"]}}),
        json!({"catalogue":{"genres":[]},"title":"Policier Drame"}),
        json!({"title":"Policier Drame"}),
    ];
    for (mode, count) in [("all", 1), ("any", 3)] {
        let args = parse(json!({
            "source":"plex","genre":"Policier","genres":["Drame"],"genreMode":mode
        }))
        .unwrap();
        let mut items = rows.to_vec();
        let coverage = catalogue::filter_events(&mut items, &args);
        assert_eq!(items.len(), count);
        assert_eq!(coverage["genreMode"], mode);
    }
    let args = parse(json!({"source":"plex","genreMode":"any"})).unwrap();
    assert!(rows.iter().all(|item| history_match(item, &args)));
    assert!(parse(json!({"source":"plex","genreMode":"invalid"})).is_none());
    assert_eq!(genre_key("Science-fiction"), genre_key("Sci-Fi"));
    assert_eq!(genre_key("Documentaire"), genre_key("Documentary"));
    assert_eq!(genre_key("Comédie"), genre_key("Comedy"));
    assert_ne!(genre_key("Animation"), genre_key("Anime"));
    assert_ne!(genre_key("Custom A"), genre_key("Custom B"));
}
