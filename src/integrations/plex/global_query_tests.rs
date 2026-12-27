use super::*;

fn page(offset: u64, total: u64, rows: Value) -> Value {
    let count = rows.as_array().unwrap().len();
    json!({"MediaContainer":{"offset":offset,"size":count,"totalSize":total,"Metadata":rows}})
}

fn append(db: &mut Connection, scan: Scan, data: Value) -> Scan {
    let index = scan.next_task(&[]).unwrap();
    store::append(db, scan, index, data, "salt").unwrap()
}

fn result(db: &mut Connection, input: Value) -> Value {
    let scan = store::load(db).unwrap().unwrap();
    let args = query::parse(input, true).unwrap();
    query::result(db, args, Some(store::viewer("salt", 5)), scan, false).unwrap()
}

#[test]
fn six_modes_distinguish_partial_observations_from_absence() {
    let mut db = Connection::open_in_memory().unwrap();
    store::load(&mut db).unwrap();
    let sections = json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"movie"}]}});
    let scan = store::reset(&mut db, super::sections(&sections).unwrap()).unwrap();
    let movies = json!([
        {"ratingKey":1,"type":"movie","title":"Mine"},
        {"ratingKey":2,"type":"movie","title":"Other"},
        {"ratingKey":3,"type":"movie","title":"Unknown"}
    ]);
    let scan = append(&mut db, scan, page(0, 3, movies));
    let all = result(&mut db, json!({"mode":"all"}));
    assert_eq!(all["matched"], 3);
    assert_eq!(all["items"][0]["evidence"], "historyNotFullyScanned");
    assert!(all["items"][0]["plays"].is_null());
    assert_eq!(all["matchCountComplete"], false);
    assert_eq!(all["paginationMayChange"], true);
    assert_eq!(all["scanState"], "inProgress");
    assert_eq!(all["coverageComplete"], false);
    assert!(all["progressPercent"].is_null());

    let events = json!([
        {"ratingKey":1,"historyKey":1,"accountID":5,"viewedAt":100},
        {"ratingKey":2,"historyKey":2,"accountID":6,"viewedAt":120},
        {"ratingKey":2,"historyKey":3,"accountID":7,"viewedAt":130}
    ]);
    let scan = append(&mut db, scan, page(0, 4, events));
    let scan = store::record_failures(&mut db, scan, &[(0, Kind::History)]).unwrap();
    let watched = result(&mut db, json!({"mode":"watched","mostPopular":true}));
    assert_eq!(watched["scanState"], "interrupted");
    assert_eq!(watched["sourceCoverage"][0]["state"], "unavailable");
    assert!((watched["progressPercent"].as_f64().unwrap() - 600.0 / 7.0).abs() < 0.001);
    assert_eq!(watched["items"][0]["id"], 2);
    assert_eq!(watched["items"][0]["plays"], 2);
    assert_eq!(watched["rankingIsExhaustive"], false);
    for mode in ["unwatched", "onlyMe", "othersNotMe", "notMe"] {
        let pending = result(&mut db, json!({"mode":mode}));
        assert_eq!(pending["matchesPending"], true);
        assert!(pending.get("matched").is_none());
        assert_eq!(pending["items"], json!([]));
        assert_eq!(pending["absenceProvesUnwatched"], false);
    }
    let inactive = result(&mut db, json!({"mode":"all","inactiveSince":200}));
    assert_eq!(inactive["matchesPending"], true);

    let last = json!([{"ratingKey":2,"historyKey":4,"accountID":6,"viewedAt":140}]);
    append(&mut db, scan, page(3, 4, last));
    for (mode, count) in [
        ("all", 3),
        ("watched", 2),
        ("unwatched", 1),
        ("onlyMe", 1),
        ("othersNotMe", 1),
        ("notMe", 2),
    ] {
        let report = result(&mut db, json!({"mode":mode}));
        assert_eq!(report["matched"], count, "{mode}");
        assert_eq!(report["matchesPending"], false);
        assert_eq!(report["matchCountComplete"], true);
        assert_eq!(report["scanState"], "completed");
        assert_eq!(report["coverageComplete"], true);
        assert_eq!(report["scanTraversalFinished"], true);
        assert_eq!(
            report["providerCoverage"]["quven"],
            "notSupportedByGlobalPlayback"
        );
        assert_eq!(report["absenceProvesUnwatched"], false);
        if mode == "notMe" {
            assert!(report.get("observedHistoryRows").is_none());
            assert!(report.get("indexedHistoryObservations").is_none());
            assert!(report["items"][0]["observedDistinctViewers"].is_null());
            assert!(report["progressPercent"].is_null());
            let history = report["sourceCoverage"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["kind"] == "history")
                .unwrap();
            assert!(history.get("reportedTotal").is_none());
            assert!(history.get("rowsScanned").is_none());
        } else {
            assert_eq!(report["progressPercent"], 100.0);
        }
    }
}

#[test]
fn incomplete_series_membership_never_certifies_logical_size() {
    let mut db = Connection::open_in_memory().unwrap();
    store::load(&mut db).unwrap();
    let data = json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"show"}]}});
    let scan = store::reset(&mut db, sections(&data).unwrap()).unwrap();
    let show = json!([{"ratingKey":1,"type":"show","title":"Series"}]);
    let scan = append(&mut db, scan, page(0, 1, show));
    let event = json!([{"ratingKey":2,"historyKey":1,"accountID":5,"viewedAt":100}]);
    let scan = append(&mut db, scan, page(0, 1, event));
    let episode = json!([{"ratingKey":2,"type":"episode","grandparentRatingKey":1,"title":"Episode",
        "Media":[{"Part":[{"id":2,"size":42}]}]}]);
    append(&mut db, scan, page(0, 2, episode));
    let result = result(&mut db, json!({"kind":"series","mode":"watched"}));
    assert_eq!(result["matched"], 1);
    assert_eq!(result["items"][0]["plays"], 1);
    assert!(result["items"][0]["logicalBytes"].is_null());
    assert!(result["knownLogicalBytes"].is_null());
    assert_eq!(result["unknownSizes"], 1);
}

#[test]
fn exhausted_but_uncertain_pages_are_not_complete_coverage() {
    let mut db = Connection::open_in_memory().unwrap();
    store::load(&mut db).unwrap();
    let data = json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"movie"}]}});
    let scan = store::reset(&mut db, sections(&data).unwrap()).unwrap();
    let row = json!([{"ratingKey":1,"type":"movie","title":"Sample"}]);
    let scan = append(&mut db, scan, page(0, 1, row));
    append(
        &mut db,
        scan,
        json!({"MediaContainer":{"size":0,"Metadata":[]}}),
    );
    let report = result(&mut db, json!({"mode":"all","advance":false}));
    assert_eq!(report["scanTraversalFinished"], true);
    assert_eq!(report["coverageComplete"], false);
    assert_eq!(report["scanState"], "partial");
    assert_eq!(report["scanRequired"], false);
    assert!(report["progressPercent"].is_null());
    assert_eq!(report["sourceCoverage"][1]["state"], "partial");
    assert_eq!(report["absenceProvesUnwatched"], false);
}

#[test]
fn personal_movie_modes_do_not_wait_for_unrelated_series_catalogue() {
    let mut db = Connection::open_in_memory().unwrap();
    store::load(&mut db).unwrap();
    let data = json!({"MediaContainer":{"size":2,"Directory":[
        {"key":"7","type":"movie"},{"key":"8","type":"show"}
    ]}});
    let scan = store::reset(&mut db, sections(&data).unwrap()).unwrap();
    let movies = json!([
        {"ratingKey":1,"type":"movie","title":"Mine"},
        {"ratingKey":2,"type":"movie","title":"Other"},
        {"ratingKey":3,"type":"movie","title":"No observation"}
    ]);
    let scan = append(&mut db, scan, page(0, 3, movies));
    let history = json!([
        {"ratingKey":1,"historyKey":1,"accountID":5,"viewedAt":100},
        {"ratingKey":2,"historyKey":2,"accountID":6,"viewedAt":110}
    ]);
    append(&mut db, scan, page(0, 2, history));
    for (mode, count) in [("onlyMe", 1), ("othersNotMe", 1), ("notMe", 2)] {
        let report = result(&mut db, json!({"mode":mode,"kind":"movie"}));
        assert_eq!(report["scanFinished"], false);
        assert_eq!(report["coverageComplete"], false);
        assert_eq!(report["queryScopeReady"], true);
        assert_eq!(report["queryCoverageComplete"], true);
        assert_eq!(report["matchCountComplete"], true);
        assert_eq!(report["paginationMayChange"], false);
        assert_eq!(report["matchesPending"], false);
        assert_eq!(report["matched"], count);
        assert_eq!(report["absenceProvesUnwatched"], false);
    }
    let pending = result(&mut db, json!({"mode":"notMe","kind":"series"}));
    assert_eq!(pending["queryScopeReady"], false);
    assert_eq!(pending["matchesPending"], true);
    let empty = result(
        &mut db,
        json!({"mode":"onlyMe","kind":"movie","genre":"unknown"}),
    );
    assert_eq!(empty["resultEvidence"], "noMatchesWithinIndexedScope");
}

#[test]
fn terminal_partial_history_labels_personal_absence_as_inconclusive() {
    let mut db = Connection::open_in_memory().unwrap();
    store::load(&mut db).unwrap();
    let data = json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"movie"}]}});
    let scan = store::reset(&mut db, sections(&data).unwrap()).unwrap();
    let row = json!([{"ratingKey":1,"type":"movie","title":"Sample"}]);
    let scan = append(&mut db, scan, page(0, 1, row));
    append(
        &mut db,
        scan,
        json!({"MediaContainer":{"size":0,"Metadata":[]}}),
    );
    let report = result(&mut db, json!({"mode":"notMe"}));
    assert_eq!(report["queryScopeReady"], true);
    assert_eq!(report["queryCoverageComplete"], false);
    assert_eq!(report["matchesMayChangeWithCoverage"], true);
    assert_eq!(
        report["items"][0]["personalEvidence"],
        "selectedViewerAbsenceInconclusive"
    );
    let empty = result(&mut db, json!({"mode":"onlyMe"}));
    assert_eq!(empty["resultEvidence"], "noMatchesInPartialScope");
}

#[test]
fn unavailable_responses_distinguish_initial_busy_and_error_states() {
    for (reason, state) in [
        ("indexNotStarted", "notStarted"),
        ("indexBusy", "busy"),
        ("plexUnavailable", "error"),
    ] {
        let report = unavailable(reason);
        assert_eq!(report["scanState"], state);
        assert_eq!(report["coverageComplete"], false);
        assert_eq!(report["queryCoverageComplete"], false);
    }
}

#[test]
fn empty_video_inventory_is_not_a_provider_error() {
    for directory in [Value::Null, json!([])] {
        let mut db = Connection::open_in_memory().unwrap();
        store::load(&mut db).unwrap();
        let data = json!({"MediaContainer":{"size":0,"totalSize":0,"Directory":directory}});
        let scan = store::reset(&mut db, sections(&data).unwrap()).unwrap();
        assert_eq!(scan.tasks.len(), 1);
        assert!(scan.tasks[0].kind == Kind::History);
        append(&mut db, scan, page(0, 0, json!([])));
        for mode in [
            "all",
            "watched",
            "unwatched",
            "onlyMe",
            "othersNotMe",
            "notMe",
        ] {
            let report = result(&mut db, json!({"mode":mode}));
            assert_eq!(report["scanState"], "completed");
            assert_eq!(report["queryCoverageComplete"], true);
            assert_eq!(report["matched"], 0);
            assert_eq!(report["resultEvidence"], "noMatchesWithinIndexedScope");
            assert_eq!(report["absenceProvesUnwatched"], false);
        }
        let missing = result(&mut db, json!({"mode":"notMe","library":99}));
        assert_eq!(missing["queryCoverageComplete"], false);
        assert_eq!(missing["matchCountComplete"], false);
        assert_eq!(missing["paginationMayChange"], true);
        assert_eq!(missing["resultEvidence"], "noMatchesInPartialScope");
    }
}

#[test]
fn uncertain_inventory_never_establishes_an_empty_scope() {
    for total in [json!(2), json!("invalid")] {
        let mut db = Connection::open_in_memory().unwrap();
        store::load(&mut db).unwrap();
        let data = json!({"MediaContainer":{"size":0,"totalSize":total,"Directory":[]}});
        let scan = store::reset(&mut db, sections(&data).unwrap()).unwrap();
        append(&mut db, scan, page(0, 0, json!([])));
        let report = result(&mut db, json!({"mode":"notMe"}));
        assert_eq!(report["scanState"], "partial");
        assert_eq!(report["queryCoverageComplete"], false);
        assert_eq!(report["resultEvidence"], "noMatchesInPartialScope");
        assert_eq!(report["absenceProvesUnwatched"], false);
    }
    assert!(sections(&json!({"MediaContainer":{"size":1}})).is_none());
}

#[test]
fn crossed_playback_reports_selected_account_without_claiming_provider_admin() {
    let mut db = Connection::open_in_memory().unwrap();
    store::load(&mut db).unwrap();
    let data = json!({"MediaContainer":{"size":1,"Directory":[{"key":"7","type":"movie"}]}});
    let scan = store::reset(&mut db, sections(&data).unwrap()).unwrap();
    let rows = json!([{"ratingKey":1,"type":"movie","title":"Sample"}]);
    let scan = append(&mut db, scan, page(0, 1, rows));
    let events = json!([{"ratingKey":1,"historyKey":1,"accountID":5,"viewedAt":100}]);
    append(&mut db, scan, page(0, 1, events));

    for mode in ["notMe", "onlyMe", "othersNotMe"] {
        let report = result(&mut db, json!({"mode":mode}));
        let identity = &report["identityEvidence"];
        assert_eq!(
            identity["selectionMethod"],
            "explicitAdministratorConfiguration"
        );
        assert_eq!(identity["providerAdminRoleVerified"], false);
        assert_eq!(identity["scope"], "administratorSelectedPersonalAccount");
        assert!(identity.get("accountId").is_none());
        assert!(identity.get("viewer").is_none());
    }
    let global = result(&mut db, json!({"mode":"all"}));
    assert!(global.get("identityEvidence").is_none());
}
