use super::*;

#[test]
fn fallback_labels_preserve_verified_movie_ids_without_claiming_identity() {
    let collection = resolved_name(&Value::Null, 88, "collection");
    let person = resolved_name(&json!("\nInvalid"), 525, "person");
    assert_eq!(collection, "TMDb collection #88");
    assert_eq!(person, "\nInvalid");
    let args = parse(json!({"name":collection,"items":[{"title":"Alien","tmdbId":348}]}))
        .expect("valid collection audit inputs");
    let audit = project(
        &args,
        Some(&json!({"movies":[{"tmdbId":348,"hasFile":true}]})),
    );
    assert_eq!(audit["counts"]["withFile"], 1);
    assert_eq!(audit["canonicalCollectionVerified"], false);
}

#[test]
fn indexed_radarr_catalog_preserves_duplicate_and_untracked_distinctions() {
    let args = parse(json!({"name":"Saga","items":[
        {"title":"A","tmdbId":1},{"title":"B","tmdbId":2},
        {"title":"C","tmdbId":3},{"title":"D","tmdbId":4}
    ]}))
    .unwrap();
    let data = json!({"movies":[
        {"tmdbId":1,"hasFile":true},{"tmdbId":1,"hasFile":false},
        {"tmdbId":1,"hasFile":true},{"tmdbId":2,"hasFile":false},
        {"tmdbId":3,"hasFile":true},{"tmdbId":0,"hasFile":true},
        {"hasFile":true}
    ]});
    let audit = project(&args, Some(&data));
    assert_eq!(audit["results"][0]["status"], "ambiguousExternalId");
    assert_eq!(audit["results"][1]["status"], "trackedWithoutFileInRadarr");
    assert_eq!(audit["results"][2]["status"], "filePresentInRadarr");
    assert_eq!(audit["results"][3]["status"], "identityCoverageIncomplete");
    assert_eq!(audit["counts"]["identityCoverageIncomplete"], 1);
    assert_eq!(audit["counts"]["withFile"], 1);
    assert_eq!(audit["counts"]["trackedWithoutFile"], 1);
    assert_eq!(audit["counts"]["notTracked"], 0);
    assert_eq!(audit["counts"]["ambiguousExternalId"], 1);
    assert_eq!(audit["counts"]["unverified"], 2);
    let mut complete = data.clone();
    complete["movies"].as_array_mut().unwrap().truncate(5);
    let resolved = project(&args, Some(&complete));
    assert_eq!(resolved["results"][3]["status"], "notTrackedInRadarr");
    assert_eq!(resolved["counts"]["notTracked"], 1);
    assert_eq!(audit["globalMediaAbsenceEstablished"], false);
}

#[test]
fn unknown_file_status_remains_unverified_in_summary() {
    let args = parse(json!({"name":"Saga","items":[
        {"title":"Unknown","tmdbId":1},{"title":"Present","tmdbId":2}
    ]}))
    .unwrap();
    let data = json!({"movies":[{"tmdbId":1},{"tmdbId":2,"hasFile":true}]});
    let audit = project(&args, Some(&data));
    assert_eq!(audit["counts"]["fileStatusUnknown"], 1);
    assert_eq!(audit["counts"]["unverified"], 1);
    assert_eq!(audit["counts"]["withFile"], 1);
    assert_eq!(audit["counts"]["ambiguousExternalId"], 0);
    assert_eq!(audit["globalMediaAbsenceEstablished"], false);
}

#[test]
fn exact_id_only_and_ambiguous_matches_stay_unverified() {
    let args = parse(json!({"name":"Alien saga","items":[
        {"title":"Alien","tmdbId":348},
        {"title":"Aliens","tmdbId":679},
        {"title":"Another","tmdbId":100}
    ]}))
    .unwrap();
    let data = json!({"movies":[
        {"id":1,"title":"Alien","tmdbId":348,"hasFile":true,"quality":"Bluray-1080p"},
        {"id":2,"title":"Aliens","tmdbId":679,"hasFile":false},
        {"id":3,"title":"Unrelated","tmdbId":100},
        {"id":4,"title":"Duplicate","tmdbId":100,"hasFile":true}
    ]});
    let result = project(&args, Some(&data));
    assert_eq!(result["counts"]["withFile"], 1);
    assert_eq!(result["counts"]["trackedWithoutFile"], 1);
    assert_eq!(result["results"][2]["status"], "ambiguousExternalId");
    assert_eq!(result["globalMediaAbsenceEstablished"], false);
    assert!(!result.to_string().contains("private"));
}

#[test]
fn scoped_absence_and_exact_id_are_never_global_proof() {
    let args = parse(json!({"name":"Collection","items":[
        {"title":"Known","tmdbId":123},{"title":"Not tracked","tmdbId":456}
    ]}))
    .unwrap();
    let data = json!({"movies":[{"id":7,"tmdbId":123,"hasFile":true,
        "title":"Different title","path":"/private/media.mkv"}]});
    let result = project(&args, Some(&data));
    assert_eq!(result["results"][0]["status"], "filePresentInRadarr");
    assert_eq!(result["results"][1]["status"], "notTrackedInRadarr");
    assert_eq!(result["providedListExhaustive"], false);
    assert_eq!(result["globalMediaAbsenceEstablished"], false);
    assert!(!result.to_string().contains("/private/media.mkv"));
}

#[test]
fn local_radarr_text_is_sanitized_without_hiding_exact_file_evidence() {
    let args = parse(json!({"name":"Collection","items":[
        {"title":"Film A","tmdbId":123},{"title":"Film B","tmdbId":456}
    ]}))
    .unwrap();
    let data = json!({"movies":[
        {"id":9,"tmdbId":123,"hasFile":true,
            "title":"Bad\nTitle","quality":"Bluray\nInjected",
            "videoCodec":"AV1\u{0000}broken"},
        {"id":10,"tmdbId":456,"hasFile":false,
            "title":"T".repeat(240),"quality":"Q".repeat(150),
            "videoCodec":"C".repeat(80)}
    ]});
    let result = project(&args, Some(&data));
    assert_eq!(result["results"][0]["status"], "filePresentInRadarr");
    assert_eq!(result["results"][0]["radarrId"], 9);
    assert!(result["results"][0]["localTitle"].is_null());
    assert!(result["results"][0]["quality"].is_null());
    assert!(result["results"][0]["videoCodec"].is_null());
    assert_eq!(
        result["results"][1]["localTitle"].as_str().unwrap().len(),
        180
    );
    assert_eq!(result["results"][1]["quality"].as_str().unwrap().len(), 100);
    assert_eq!(
        result["results"][1]["videoCodec"].as_str().unwrap().len(),
        40
    );
    assert_eq!(result["counts"]["withFile"], 1);
}

#[test]
fn malformed_or_error_catalog_is_never_treated_as_empty_radarr() {
    let args = parse(json!({"name":"Saga","items":[
        {"title":"Film A","tmdbId":1},{"title":"Film B","tmdbId":2}
    ]}))
    .unwrap();
    for bad in [
        json!({}),
        json!({"movies":null}),
        json!({"movies":[],"error":"upstream unavailable"}),
    ] {
        let audit = project(&args, Some(&bad));
        assert_eq!(audit["availability"], "unavailable");
        assert_eq!(audit["counts"]["unverified"], 2);
        assert_eq!(audit["counts"]["notTracked"], 0);
        assert_eq!(audit["results"][0]["status"], "sourceUnavailable");
        assert_eq!(audit["results"][1]["status"], "sourceUnavailable");
    }
    let empty = project(&args, Some(&json!({"movies":[]})));
    assert_eq!(empty["availability"], "confirmed");
    assert_eq!(empty["counts"]["notTracked"], 2);
}

#[test]
fn unavailable_catalog_and_duplicate_requests_are_conservative() {
    let args = parse(json!({"name":"Disney","items":[
        {"title":"Example","tmdbId":22}
    ]}))
    .unwrap();
    assert_eq!(
        project(&args, None)["results"][0]["status"],
        "sourceUnavailable"
    );
    assert_eq!(project(&args, None)["counts"]["unverified"], 1);
    assert!(parse(json!({"name":"Disney","items":[
        {"title":"A","tmdbId":1},{"title":"B","tmdbId":1}
    ]}))
    .is_none());
    assert!(parse(json!({"name":"Disney","items":[
        {"title":"Missing","tmdbId":0}
    ]}))
    .is_none());
}
