use super::*;

#[test]
fn plex_guids_require_consistent_external_identity() {
    let movies = json!({"movies":[
        {"id":7,"tmdbId":123,"imdbId":"tt123"},
        {"id":8,"tmdbId":999,"imdbId":"tt999"}
    ]});
    let mut events = vec![
        json!({"kind":"movie","externalIds":["tmdb://123","imdb://tt123"]}),
        json!({"kind":"movie","externalIds":["tmdb://123","imdb://tt999"]}),
        json!({"kind":"movie","externalIds":["tmdb://123","imdb://ttUNKNOWN"]}),
    ];
    attach_catalogue(&mut events, Some(&movies), None);
    assert_eq!(events[0]["catalogue"]["id"], 7);
    assert_eq!(events[1]["catalogue"]["availability"], "unknown");
    assert_eq!(events[2]["catalogue"]["availability"], "unknown");
}

#[test]
fn ambiguous_catalogue_ids_are_never_confirmed() {
    let mut events = vec![json!({"kind":"movie","tmdbId":123})];
    let movies = json!({"movies":[
        {"id":1,"tmdbId":123},
        {"id":2,"tmdbId":123}
    ]});
    attach_catalogue(&mut events, Some(&movies), None);
    assert_eq!(events[0]["catalogue"]["availability"], "unknown");
}

#[test]
fn exact_id_match_enriches_only_unique_catalogue_entry() {
    let mut events = vec![
        json!({"kind":"movie","tmdbId":123,"title":"Other Title"}),
        json!({"kind":"episode","seriesTvdbId":44}),
        json!({"kind":"movie","title":"Crime"}),
    ];
    let movies = json!({"movies":[{"id":7,"tmdbId":123,
        "title":"Alien","genres":["Science Fiction"],"hasFile":true}]});
    let series = json!({"series":[{"id":9,"tvdbId":44,
        "title":"Series","genres":["Documentary"]}]});
    attach_catalogue(&mut events, Some(&movies), Some(&series));
    assert_eq!(events[0]["catalogue"]["availability"], "confirmed");
    assert_eq!(events[0]["catalogue"]["id"], 7);
    assert_eq!(
        events[0]["catalogue"]["identityConfidence"],
        "exactUniqueExternalId"
    );
    assert_eq!(events[1]["catalogue"]["id"], 9);
    assert_eq!(events[2]["catalogue"]["availability"], "unknown");
}
#[test]
fn quven_series_tmdb_requires_unique_consistent_parent_identity() {
    let series = json!({"series":[{"id":9,"tmdbId":123,"tvdbId":44}]});
    let mut events = vec![
        json!({"kind":"episode","seriesTmdbId":123}),
        json!({"kind":"episode","seriesTmdbId":123,"seriesTvdbId":99}),
        json!({"kind":"episode","tmdbId":123}),
    ];
    attach_catalogue(&mut events, None, Some(&series));
    assert_eq!(events[0]["catalogue"]["id"], 9);
    assert_eq!(events[0]["catalogue"]["identitySource"], "seriesTmdbId");
    assert_eq!(events[1]["catalogue"]["availability"], "unknown");
    assert_eq!(events[2]["catalogue"]["reason"], "missingExternalId");
}

#[test]
fn parent_tvdb_survives_missing_but_not_conflicting_tmdb() {
    let event = json!({"kind":"episode","seriesTvdbId":44,"seriesTmdbId":123});
    for id in [Value::Null, json!(0), json!(123), json!(999)] {
        let series = json!({"series":[{"id":7,"tvdbId":44,"tmdbId":id}]});
        let mut rows = vec![event.clone(), json!({"kind":"episode","seriesTmdbId":123})];
        attach_catalogue(&mut rows, None, Some(&series));
        assert_eq!(rows[0]["catalogue"]["id"] == 7, id != 999);
        assert_eq!(rows[1]["catalogue"]["id"] == 7, id == 123);
    }
}

#[test]
fn empty_provider_genres_are_not_missing_filter_evidence() {
    let args = parse(json!({"source":"plex","genre":"Crime"})).unwrap();
    let mut rows = vec![
        json!({"plexMetadata":{"genres":[]}}),
        json!({"plexMetadata":{"genres":null},"plexMetadataStatus":"unavailable"}),
        json!({"catalogue":{"genres":["Crime"]},"plexMetadata":{"genres":[]}}),
    ];
    fill_missing_genres(&mut rows);
    assert_eq!(rows[0]["catalogue"]["genreStatus"], "explicitlyEmpty");
    let coverage = filter_events(&mut rows, &args);
    assert_eq!(coverage["missingRequestedGenres"], 1);
    assert_eq!(coverage["explicitlyEmptyRequestedGenres"], 1);
    assert_eq!(coverage["plexMetadataStatusCounts"]["unavailable"], 1);
    assert_eq!(coverage["matched"], 1);
}

#[test]
fn plex_genres_fill_only_missing_catalogue_evidence() {
    let args = parse(json!({
        "source":"plex","query":"example","genres":["Documentaire","Crime"],
        "after":"2024-01-01"
    }))
    .unwrap();
    let mut rows = vec![
        json!({"catalogue":{"availability":"confirmed","genres":[],"title":"Example"},
            "plexMetadata":{"genres":["Documentary","Crime"]},"viewedAt":1710000000}),
        json!({"catalogue":{"genres":["Drama"],"title":"Example"},
            "plexMetadata":{"genres":["Documentary","Crime"]},"viewedAt":1710000000}),
        json!({}),
    ];
    fill_missing_genres(&mut rows);
    let coverage = filter_events(&mut rows, &args);
    assert_eq!(coverage["considered"], 3);
    assert_eq!(coverage["matched"], 1);
    assert_eq!(coverage["missingRequestedTitles"], 1);
    assert_eq!(coverage["missingRequestedGenres"], 1);
    assert_eq!(coverage["missingRequestedDates"], 1);
    assert_eq!(rows[0]["catalogue"]["genreEvidence"], "plexMetadata");
}

#[test]
fn plex_parent_tmdb_guid_matches_series_not_episode_id() {
    let series = json!({"series":[{"id":7,"tmdbId":123,"tvdbId":44}]});
    let mut items = [
        json!({"kind":"episode","externalIds":["tmdb://123"]}),
        json!({"kind":"episode","externalIds":["tmdb://999","tvdb://44"]}),
    ];
    attach_catalogue(&mut items, None, Some(&series));
    assert_eq!(items[0]["catalogue"]["id"], 7);
    assert_eq!(items[0]["catalogue"]["tvdbId"], 44);
    assert_eq!(items[1]["catalogue"]["availability"], "unknown");
}

#[test]
fn large_missing_genre_fixture_reports_coverage_before_pagination_and_filtering() {
    const EVENTS: usize = 10_216;
    const UNKNOWN: usize = 10_070;
    let rows: Vec<_> = (0..EVENTS)
        .map(|id| {
            if id < UNKNOWN {
                json!({"kind":"movie","viewedAt":id})
            } else {
                json!({"kind":"movie","viewedAt":id,
                    "plexMetadata":{"genres":["Crime"],"observedAt":123}})
            }
        })
        .collect();
    for genre in [Value::Null, json!("Crime"), json!("Documentary")] {
        let args = parse(json!({"source":"plex","indexed":true,"genre":genre})).unwrap();
        let mut items = rows.clone();
        fill_missing_genres(&mut items);
        let report = filter_events(&mut items, &args);
        assert_eq!(report["genreCoverage"]["knownEvents"], EVENTS - UNKNOWN);
        assert_eq!(report["genreCoverage"]["unknownEvents"], UNKNOWN);
        assert_eq!(report["genreCoverage"]["oldestPlexMetadataObservedAt"], 123);
        assert_eq!(report["genreCoverage"]["completeHistoryEstablished"], false);
        assert_eq!(
            items.len(),
            if genre.is_null() {
                EVENTS
            } else if genre == "Crime" {
                EVENTS - UNKNOWN
            } else {
                0
            }
        );
    }
}

#[test]
fn indexed_catalogue_matches_large_history_and_rejects_conflicts() {
    let movies = json!({"movies":(1..=4_000)
        .map(|id| json!({"id":id,"tmdbId":id,"genres":["Crime"]}))
        .collect::<Vec<_>>()});
    let mut rows: Vec<_> = (0..10_216)
        .map(|id| json!({"kind":"movie","tmdbId":id % 4_000 + 1}))
        .collect();
    rows.push(json!({"kind":"movie","tmdbId":1,"externalIds":["tmdb://2"]}));
    rows.push(json!({"kind":"track","seriesTvdbId":1}));
    rows.push(json!({"kind":"movie","externalIds":["imdb://"]}));
    let series = json!({"series":[{"id":1,"tvdbId":1,"genres":["Drama"]}]});
    attach_catalogue(&mut rows, Some(&movies), Some(&series));
    assert!(rows[..10_216]
        .iter()
        .all(|row| row["catalogue"]["id"] == row["tmdbId"]));
    assert_eq!(rows[10_216]["catalogue"]["availability"], "unknown");
    assert!(rows[10_217]["catalogue"].is_null());
    assert_eq!(rows[10_218]["catalogue"]["reason"], "missingExternalId");
}

#[test]
fn historical_tags_filter_before_pagination_with_unknowns_kept_separate() {
    let page = json!({"items":[
        {"type":"episode","genres":["Policier","Documentaire"]},
        {"type":"movie","genres":["Crime","Comédie"]},
        {"type":"movie"}
    ]});
    let data = projection::project(Source::Plex, &page, 0);
    for (mode, count) in [("all", 1), ("any", 2)] {
        let args = parse(json!({"source":"plex","genres":["Crime","Documentary"],
            "genreMode":mode,"indexed":true}))
        .unwrap();
        let mut rows = data["items"].as_array().unwrap().clone();
        fill_missing_genres(&mut rows);
        let report = filter_events(&mut rows, &args);
        assert_eq!(rows.len(), count);
        assert_eq!(report["genreCoverage"]["eventsWithGenres"], 2);
        assert_eq!(report["genreCoverage"]["eventsWithoutGenres"], 1);
        assert_eq!(report["genreCoverage"]["absenceConclusive"], false);
        assert_eq!(rows[0]["catalogue"]["genreEvidence"], "plexHistory");
    }
}

#[test]
fn explicit_empty_history_is_known_and_richer_metadata_can_enrich_it() {
    let args = parse(json!({
        "source":"plex","combined":true,"group":true,"genre":"Comédie"
    }))
    .unwrap();
    let page = json!({"items":[
        {"type":"movie","genres":[]},
        {"type":"movie","genres":[]},
        {"type":"episode"}
    ]});
    let projected = projection::project(Source::Plex, &page, 0);
    let mut rows = projected["items"].as_array().unwrap().clone();
    assert_eq!(rows[0]["historyGenres"], json!([]));
    assert!(rows[2]["historyGenres"].is_null());
    for row in &mut rows {
        row["source"] = json!("plex");
    }
    rows[1]["plexMetadata"] = json!({"genres":["Comedy"]});
    rows.push(json!({"source":"quven","kind":"movie"}));
    fill_missing_genres(&mut rows);
    assert_eq!(rows[0]["catalogue"]["genreEvidence"], "plexHistory");
    assert_eq!(rows[0]["catalogue"]["genreStatus"], "explicitlyEmpty");
    assert_eq!(rows[1]["catalogue"]["genreEvidence"], "plexMetadata");
    assert!(rows[3]["catalogue"]["genres"].is_null());
    let report = filter_events(&mut rows, &args);
    assert_eq!(report["genreCoverage"]["knownEvents"], 2);
    assert_eq!(report["genreCoverage"]["unknownEvents"], 2);
    assert_eq!(report["genreCoverage"]["explicitlyEmptyEvents"], 1);
    assert_eq!(report["genreCoverage"]["bySource"][0]["source"], "plex");
    assert_eq!(report["genreCoverage"]["bySource"][0]["withGenres"], 1);
    assert_eq!(report["genreCoverage"]["bySource"][1]["source"], "quven");
    assert_eq!(report["genreCoverage"]["bySource"][1]["withoutGenres"], 1);
    assert_eq!(report["genreCoverage"]["absenceConclusive"], false);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["source"], "plex");
}

#[test]
fn coverage_splits_source_and_kind_before_genre_filtering_without_private_labels() {
    let args =
        parse(json!({"source":"plex","combined":true,"group":true,"genre":"Drame"})).unwrap();
    let mut rows = vec![
        json!({"source":"plex","kind":"episode","historyGenres":["Drama"]}),
        json!({"source":"plex","kind":"episode","historyGenres":[]}),
        json!({"source":"plex","kind":"movie","title":"private-title"}),
        json!({"source":"quven","kind":"episode","catalogue":{"genres":["Drame"]}}),
        json!({"source":"quven","kind":"episode"}),
        json!({"source":"private-source","kind":"private-type","historyGenres":["private-tag"]}),
    ];
    fill_missing_genres(&mut rows);
    let filtered = filter_events(&mut rows, &args);
    assert_eq!(rows.len(), 2);
    let coverage = &filtered["genreCoverage"];
    assert_eq!(coverage["byKind"]["episode"]["considered"], 4);
    assert_eq!(coverage["byKind"]["episode"]["withGenres"], 2);
    assert_eq!(coverage["byKind"]["episode"]["explicitlyEmpty"], 1);
    assert_eq!(coverage["byKind"]["episode"]["unknown"], 1);
    assert_eq!(coverage["byKind"]["movie"]["unknown"], 1);
    assert_eq!(coverage["byKind"]["other"]["considered"], 1);
    let plex = &coverage["bySource"][0]["byKind"]["episode"];
    assert_eq!(plex["known"], 2);
    assert_eq!(plex["withoutGenres"], 1);
    assert_eq!(coverage["bySource"][1]["byKind"]["episode"]["unknown"], 1);
    assert!(!coverage.to_string().contains("private-"));
}

#[test]
fn parent_genres_never_overwrite_an_observed_episode_label() {
    let mut items = [
        json!({"kind":"episode","historyGenres":["Drama"],"plexMetadata":{"genres":["Crime"]}}),
        json!({"kind":"episode","plexMetadata":{"genres":["Crime"]}}),
        json!({"kind":"episode","historyGenres":["Drama"],
            "catalogue":{"genres":["Adventure"],"genreEvidence":"arrCatalogue"}}),
    ];
    fill_missing_genres(&mut items);
    assert_eq!(items[0]["catalogue"]["genreScope"], "episode");
    assert_eq!(items[0]["catalogue"]["genres"], json!(["Drama"]));
    assert_eq!(items[1]["catalogue"]["genreScope"], "series");
    assert_eq!(items[2]["catalogue"]["genreScope"], "series");
    assert_eq!(items[2]["catalogue"]["genres"], json!(["Adventure"]));
    assert_eq!(items[2]["historyGenres"], json!(["Drama"]));
}
