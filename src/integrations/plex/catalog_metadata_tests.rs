use super::*;

#[test]
fn inventory_projects_notification_metadata_without_raw_tags() {
    let data = json!({"MediaContainer":{"Metadata":[{
        "ratingKey":"12","title":"Episode","type":"episode",
        "duration":1200000,"grandparentTitle":"Series","librarySectionID":"3",
        "Genre":[{"tag":"Drama","private":"secret"},{"tag":""}],
        "Collection":[{"tag":"Saga"}],"parentIndex":2,"index":4
    }]}});
    let page = inventory(&data, 0).unwrap();
    let item = &page["items"][0];
    assert_eq!(item["duration"], 1200000);
    assert_eq!(item["series"], "Series");
    assert_eq!(item["libraryId"], 3);
    assert_eq!(item["genres"], json!(["Drama"]));
    assert_eq!(item["collections"], json!(["Saga"]));
    assert!(!page.to_string().contains("secret"));
}

#[test]
fn history_rejects_mismatched_provider_page_envelope() {
    let mut data = json!({"MediaContainer":{
        "offset":50,"size":1,"totalSize":51,"Metadata":[{"ratingKey":1}]
    }});
    assert!(history(&data, 50).is_ok());
    assert!(history(&data, 0).is_err());
    data["MediaContainer"]["size"] = json!(2);
    assert!(history(&data, 50).is_err());
    data["MediaContainer"]["size"] = json!("1");
    assert!(history(&data, 50).is_err());
    let legacy = json!({"MediaContainer":{"Metadata":[{"ratingKey":1}]}});
    assert!(history(&legacy, 0).is_ok());
}
