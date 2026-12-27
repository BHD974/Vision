use super::*;

fn page(rows: Value) -> Value {
    json!({"MediaContainer":{
        "librarySectionID":7,"offset":0,"size":rows.as_array().unwrap().len(),
        "totalSize":rows.as_array().unwrap().len(),"Metadata":rows
    }})
}

#[test]
fn current_filter_evidence_is_not_history_or_complete_snapshot() {
    let data = page(json!([{"ratingKey":"12","type":"movie","secret":"private"}]));
    let result = project(&data, 7, 0, Filter::Unwatched).unwrap();
    assert_eq!(result["items"], json!([{"id":"12","viewCount":null}]));
    assert_eq!(result["absenceProvesUnwatched"], false);
    assert_eq!(result["snapshotComplete"], false);
    assert!(!result.to_string().contains("secret"));
    assert!(project(&data, 8, 0, Filter::All).is_err());
    assert!(project(&data, 7, 1, Filter::All).is_err());
}

#[test]
fn inconsistent_duplicate_and_malformed_evidence_is_rejected() {
    for (row, filter) in [
        (
            json!({"ratingKey":"12","type":"movie","viewCount":0}),
            Filter::Watched,
        ),
        (
            json!({"ratingKey":"12","type":"movie","viewCount":1}),
            Filter::Unwatched,
        ),
        (
            json!({"ratingKey":"12","type":"movie","viewCount":-1}),
            Filter::All,
        ),
        (json!({"ratingKey":"12","type":"episode"}), Filter::All),
    ] {
        assert!(project(&page(json!([row])), 7, 0, filter).is_err());
    }
    let row = json!({"ratingKey":"12","type":"movie"});
    assert!(project(&page(json!([row.clone(), row])), 7, 0, Filter::All).is_err());
    let mut incomplete = page(json!([]));
    incomplete["MediaContainer"]["totalSize"] = json!(1);
    assert!(project(&incomplete, 7, 0, Filter::All).is_err());
}

#[test]
fn section_evidence_must_agree_for_every_partition_and_every_row() {
    for filter in [Filter::All, Filter::Watched, Filter::Unwatched] {
        let mut data = page(json!([
            {"ratingKey":12,"type":"movie"},
            {"ratingKey":13,"type":"movie","librarySectionID":"7"}
        ]));
        assert!(project(&data, 7, 0, filter).is_ok());
        for section in [json!(8), json!("8"), json!(null), json!(false), json!("")] {
            data["MediaContainer"]["Metadata"][1]["librarySectionID"] = section;
            assert!(project(&data, 7, 0, filter).is_err());
        }
    }
}
