use super::*;

#[test]
fn full_index_retains_newest_plex_event() {
    let mut index = Index {
        events: (0..MAX_EVENTS)
            .map(|stamp| json!({"viewedAt":stamp}))
            .collect(),
        ..Index::default()
    };
    merge(&mut index, &[json!({"viewedAt":MAX_EVENTS})]);
    assert_eq!(index.events.len(), MAX_EVENTS);
    assert_eq!(index.events[0]["viewedAt"], MAX_EVENTS);
    assert!(index.truncated);
}

#[test]
fn coverage_never_exposes_playback_data_or_connection_ids() {
    let index = Index {
        connection: "private".into(),
        events: vec![json!({"title":"private"})],
        truncated: true,
        ..Index::default()
    };
    let report = coverage(Source::Plex, &index);
    assert_eq!(report["events"], 1);
    assert_eq!(report["indexTruncated"], true);
    assert_eq!(report["retentionLimit"], MAX_EVENTS);
    assert_eq!(report["completeHistoryEstablished"], false);
    assert!(!report.to_string().contains("private"));
}

#[test]
fn coverage_reports_observed_dates_not_complete_history() {
    let index = Index {
        events: vec![
            json!({"viewedAt":86401}),
            json!({"viewedAt":1}),
            json!({"title":"Example"}),
        ],
        ..Index::default()
    };
    let report = coverage(Source::Plex, &index);
    assert_eq!(report["oldestIndexedEventUtc"], "1970-01-01T00:00:01Z");
    assert_eq!(report["newestIndexedEventUtc"], "1970-01-02T00:00:01Z");
    assert_eq!(report["eventsWithUnknownDate"], 1);
    assert_eq!(report["completeHistoryEstablished"], false);
    let empty = coverage(Source::Plex, &Index::default());
    assert!(empty["oldestIndexedEventUtc"].is_null());
    assert!(empty["newestIndexedEventUtc"].is_null());
}

#[test]
fn combined_history_never_claims_a_shared_account_from_a_profile_key() {
    let args = parse(json!({"source":"plex","combined":true,"group":true})).unwrap();
    let index = Index {
        events: vec![json!({"title":"private"})],
        ..Index::default()
    };
    let plex = coverage(Source::Plex, &index);
    let quven = coverage(Source::Quven, &index);
    let sources = vec![plex, quven];
    let mut report = json!({});
    annotate(&mut report, &args, true, 2, sources);
    let evidence = &report["identityEvidence"];
    assert_eq!(evidence["crossSourceIdentityVerified"], false);
    assert_eq!(evidence["providerAdminRoleVerified"], false);
    let rows = &report["sourceCoverage"];
    assert_eq!(rows[0]["identityEvidence"]["eventIdentityMatched"], true);
    assert_eq!(rows[1]["identityEvidence"]["eventIdentityMatched"], false);
    assert_eq!(
        rows[1]["identityEvidence"]["providerAdminRoleVerified"],
        false
    );
    assert_eq!(rows[1]["identityEvidence"]["scope"], "profileScopedMcpKey");
    assert!(!report.to_string().contains("private"));
}

#[test]
fn repeated_scan_does_not_duplicate_identical_events() {
    let mut index = Index::default();
    let event = json!({"kind":"movie","title":"Example","viewedAt":123});
    merge(&mut index, std::slice::from_ref(&event));
    merge(&mut index, std::slice::from_ref(&event));
    assert_eq!(index.events.len(), 1);
    let another = json!({"kind":"movie","title":"Other","viewedAt":123});
    merge(&mut index, &[event, another.clone(), another.clone()]);
    assert_eq!(index.events.len(), 2);
    assert_eq!(index.events[1], another);
}
#[test]
fn combined_events_sort_across_sources_without_losing_overlaps() {
    let mut events = vec![
        json!({"source":"plex","viewedAt":86401}),
        json!({"source":"plex","viewedAt":1}),
        json!({"source":"quven","endedUtc":"1970-01-03T00:00:00Z"}),
        json!({"source":"quven","endedUtc":"1970-01-02T00:00:01Z"}),
        json!({"source":"quven","endedUtc":"unknown"}),
    ];
    sort_events(&mut events);
    assert_eq!(events.len(), 5);
    assert_eq!(events[0]["endedUtc"], "1970-01-03T00:00:00Z");
    assert_eq!(events[1]["source"], "plex");
    assert_eq!(events[2]["source"], "quven");
    assert_eq!(events[3]["viewedAt"], 1);
    assert_eq!(events[4]["endedUtc"], "unknown");
}

#[test]
fn persisted_cursor_never_overflows_the_source_offset() {
    assert_eq!(resume_page(MAX_PAGE), MAX_PAGE);
    assert_eq!(resume_page(MAX_PAGE + 1), 0);
    assert_eq!(resume_page(u64::MAX), 0);
}

#[tokio::test]
async fn stale_connection_cannot_be_used_to_save_an_index() {
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    let old = crate::models::RadarrSettings {
        url: "http://127.0.0.1:1234".into(),
        api_key: "test-old".into(),
    };
    let expected = fingerprint(&old).unwrap();
    *c.plex.write().await = Some(crate::models::RadarrSettings {
        api_key: "test-new".into(),
        ..old
    });
    let items = [json!({"title":"Old connection"})];
    assert!(
        !store(
            &c,
            &IdentitySnapshot {
                identity: PersonalIdentity::default(),
                revision: 0,
            },
            Source::Plex,
            &expected,
            &items,
            0,
            None,
        )
        .await
    );
    assert!(!bindings_current(&c, &[(Source::Plex, expected)]).await);
}

#[tokio::test]
async fn combined_coverage_reports_unavailable_sources_without_fabricated_zero_counts() {
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    let args = parse(json!({"source":"plex","group":true,"combined":true})).unwrap();
    let report = read(&c, &PersonalIdentity::default(), &args, 0).await;
    assert_eq!(report["availability"], "unavailable");
    let rows = report["sourceCoverage"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["reason"], "personalIdentityNotConfigured");
    assert_eq!(rows[1]["reason"], "connectionUnavailable");
    assert_eq!(rows[2]["reason"], "personalIdentityNotConfigured");
    assert!(rows.iter().all(|row| row["events"].is_null()));
}

#[tokio::test]
async fn stale_identity_revision_cannot_repopulate_reset_index() {
    let c = crate::router_tests::test_state(&std::env::temp_dir());
    let settings = crate::models::RadarrSettings {
        url: "http://127.0.0.1:1234".into(),
        api_key: "test-key".into(),
    };
    let expected = fingerprint(&settings).unwrap();
    *c.plex.write().await = Some(settings);
    let profile = IdentitySnapshot {
        identity: PersonalIdentity::default(),
        revision: 0,
    };
    c.gateway
        .history_revision
        .fetch_add(2, std::sync::atomic::Ordering::SeqCst);
    assert!(!profile.current(&c));
    assert!(
        !store(
            &c,
            &profile,
            Source::Plex,
            &expected,
            &[json!({"title":"Stale observation"})],
            0,
            None,
        )
        .await
    );
}

#[tokio::test]
async fn grouped_multi_page_reads_keep_totals_and_continue_at_the_next_unread_page() {
    let dir = std::env::temp_dir().join(format!("personal-pages-{}", std::process::id()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let settings = crate::models::RadarrSettings {
        url: "http://127.0.0.1:1".into(),
        api_key: "fixture".into(),
    };
    let connection = fingerprint(&settings).unwrap();
    *c.plex.write().await = Some(settings);
    let selected = json!({"plexAccountId":7});
    let identity: PersonalIdentity = serde_json::from_value(selected).unwrap();
    let events = (1..=151)
        .map(|id| json!({"kind":"movie","title":"Same title","tmdbId":id,"viewedAt":id}))
        .collect();
    let index = Index {
        identity: identity.clone(),
        connection,
        events,
        ..Index::default()
    };
    file(&c, Source::Plex).save(&index).await.unwrap();
    let request = |page, pages| {
        parse(json!({"source":"plex","group":true,"page":page,"pages":pages})).unwrap()
    };
    let first = read(&c, &identity, &request(0, 2), 0).await;
    assert_eq!(first["matchedResults"], 151);
    assert_eq!(first["items"].as_array().unwrap().len(), 100);
    assert_eq!(first["nextPage"], 2);
    let last = read(&c, &identity, &request(2, 2), 0).await;
    assert_eq!(last["items"].as_array().unwrap().len(), 51);
    assert!(last["nextPage"].is_null());
    let single = read(&c, &identity, &request(0, 4), 0).await;
    let mut joined = first["items"].as_array().unwrap().clone();
    joined.extend_from_slice(last["items"].as_array().unwrap());
    assert_eq!(json!(joined), single["items"]);
    assert_eq!(single["personalEventsConsidered"], 151);
    assert_eq!(single["completeHistoryEstablished"], false);
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[test]
fn shared_media_identity_keeps_provider_observations_and_unresolved_events_separate() {
    let events = [
        json!({"source":"plex","kind":"episode","seriesTvdbId":44,"seasonNumber":1,
            "episodeNumber":2,"catalogue":{"genres":["Drame"]}}),
        json!({"source":"quven","kind":"episode","seriesTvdbId":44,"seasonNumber":1,
            "episodeNumber":2,"catalogue":{"genres":["Drama"]}}),
        json!({"source":"quven","kind":"episode","seriesTitle":"Unconfirmed"}),
    ];
    let groups = groups::summarize(&events);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0]["playEvents"], 2);
    assert_eq!(groups[0]["observedEpisodes"], json!([[1, 2]]));
    assert_eq!(groups[0]["uniquePlayCountEstablished"], false);
    let counts = json!({"plex":1,"quven":1});
    assert_eq!(groups[0]["observationsBySource"], counts);
    assert_eq!(groups[0]["genres"].as_array().unwrap().len(), 1);
    assert_eq!(groups[1]["kind"], "unresolved");
    assert_eq!(groups[1]["observationsBySource"], json!({"quven":1}));
}

#[test]
fn grouping_explains_the_gap_between_rows_and_eligible_titles() {
    let events = vec![
        json!({"source":"plex","kind":"movie","tmdbId":44}),
        json!({"source":"quven","kind":"movie","tmdbId":44}),
        json!({"source":"plex","kind":"episode","seriesTvdbId":10}),
        json!({"source":"plex","kind":"movie","title":"Unknown"}),
    ];
    let args = parse(json!({"source":"plex","group":true,"combined":true})).unwrap();
    let mut stats = statistics::summarize(&events, &args);
    let groups = groups::filtered(events, &args, &mut stats);
    assert_eq!(groups.len(), 3);
    let counts = &stats["grouping"];
    assert_eq!(counts["observations"], 4);
    assert_eq!(counts["resolvedGroups"], 2);
    assert_eq!(counts["multiSourceGroups"], 1);
    assert_eq!(counts["unresolvedObservations"], 1);
    assert_eq!(counts["groupsWithTmdbId"], 1);
    assert_eq!(counts["resultRows"], 3);
    assert_eq!(counts["byKind"]["series"]["withoutGenres"], 1);
    assert_eq!(counts["byKind"]["movie"]["resolvedGroups"], 1);
    let base = json!({"source":"plex","group":true,"pages":2});
    for (field, value) in [("recommend", json!(true)), ("series_id", json!(7))] {
        let mut input = base.clone();
        input[field] = value;
        assert!(parse(input).is_none());
    }
}

#[path = "mcp_history_parent_tests.rs"]
mod parent_tests;

#[tokio::test]
async fn unified_timeline_pages_keep_source_identity_and_private_refs_separate() {
    let args = parse(json!({"source":"plex","combined":true,"indexed":true})).unwrap();
    let dir = std::env::temp_dir().join(format!("memory-timeline-{}", std::process::id()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let c = crate::router_tests::test_state(&dir);
    let identity: PersonalIdentity = serde_json::from_value(json!({
        "plexAccountId":7,"jellyfinUserId":"0123456789abcdef0123456789abcdef"
    }))
    .unwrap();
    *c.plex.write().await = Some(crate::models::RadarrSettings {
        url: "http://127.0.0.1:1".into(),
        api_key: "fixture-plex".into(),
    });
    *c.jellyfin.write().await = Some(crate::models::RadarrSettings {
        url: "http://127.0.0.1:2".into(),
        api_key: "fixture-jellyfin".into(),
    });
    *c.quven_mcp.write().await = Some(
        serde_json::from_value(json!({
            "url":"http://127.0.0.1:3","apiKey":"qva_fixture_quven","enabled":true
        }))
        .unwrap(),
    );
    for (source, events) in [
        (
            Source::Plex,
            (1..=50)
                .map(|id| json!({"kind":"movie","tmdbId":id,"viewedAt":id}))
                .collect::<Vec<_>>(),
        ),
        (
            Source::Quven,
            vec![
                json!({"kind":"movie","tmdbId":50,"endedUtc":"1970-01-01T00:01:00Z",
                "completion":"completed","privateEventRef":"private-fixture"}),
            ],
        ),
        (
            Source::Jellyfin,
            vec![
                json!({"kind":"episode","viewedAt":55,"completion":"unknown",
                "evidenceType":"userPlaybackSnapshot"}),
            ],
        ),
    ] {
        let binding = connection(&c, source).await.unwrap();
        file(&c, source)
            .save(&Index {
                identity: identity.clone(),
                connection: binding,
                events,
                ..Index::default()
            })
            .await
            .unwrap();
    }
    let first = read(&c, &identity, &args, 0).await;
    assert_eq!(first["grouped"], false);
    assert_eq!(first["matchedResults"], 52);
    assert_eq!(first["items"].as_array().unwrap().len(), 50);
    assert_eq!(first["items"][0]["source"], "quven");
    assert_eq!(first["items"][1]["source"], "jellyfin");
    assert_eq!(first["items"][2]["source"], "plex");
    assert_eq!(first["items"][2]["tmdbId"], 50);
    assert_eq!(first["items"][0]["completion"], "completed");
    assert_eq!(first["items"][1]["completion"], "unknown");
    assert_eq!(
        first["identityEvidence"]["crossSourceIdentityVerified"],
        false
    );
    assert_eq!(first["completeHistoryEstablished"], false);
    assert!(!first.to_string().contains("private-fixture"));
    assert_eq!(first["nextPage"], 1);
    let next = parse(json!({"source":"plex","combined":true,"indexed":true,"page":1})).unwrap();
    let last = read(&c, &identity, &next, 0).await;
    assert_eq!(last["matchedResults"], 52);
    assert_eq!(last["items"].as_array().unwrap().len(), 2);
    assert_eq!(last["items"][1]["tmdbId"], 1);
    assert!(last["nextPage"].is_null());
    let other: PersonalIdentity = serde_json::from_value(json!({"plexAccountId":8})).unwrap();
    let denied = read(&c, &other, &args, 0).await;
    assert_eq!(denied["availability"], "unavailable");
    assert_eq!(denied["items"], json!([]));
    tokio::fs::remove_dir_all(dir).await.unwrap();
}
