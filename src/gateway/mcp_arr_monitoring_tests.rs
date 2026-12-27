use super::*;

#[test]
fn series_monitoring_counts_missing_files_across_all_matching_episodes() {
    let value = json!({
        "seriesSummary":{"tvdbId":51,"seriesType":"anime","monitored":true,
            "qualityProfileId":2,"path":"private"},
        "episodes":[
            {"id":1,"seriesId":7,"seasonNumber":1,"hasFile":false,"monitored":true},
            {"id":2,"seriesId":7,"seasonNumber":1,"hasFile":false,"monitored":false},
            {"id":3,"seriesId":7,"seasonNumber":1,"hasFile":false,"monitored":"invalid"},
            {"id":4,"seriesId":7,"seasonNumber":1,"hasFile":true,"monitored":true},
            {"id":5,"seriesId":7,"seasonNumber":1,"monitored":true},
            {"id":6,"seriesId":7,"seasonNumber":2,"hasFile":false,"monitored":true},
            {"id":7,"seriesId":8,"seasonNumber":1,"hasFile":false,"monitored":true}
        ]
    });
    let args = SeriesArgs {
        series_id: 7,
        season: Some(1),
        offset: 4,
    };
    let result = series_projection(&value, &args);
    assert_eq!(result["tvdbId"], 51);
    assert_eq!(result["seriesType"], "anime");
    assert_eq!(result["monitored"], true);
    assert_eq!(result["qualityProfileId"], 2);
    assert_eq!(result["episodes"].as_array().unwrap().len(), 1);
    let counts = &result["completeness"];
    assert_eq!(counts["withoutFile"], 3);
    assert_eq!(counts["withoutFileMonitored"], 1);
    assert_eq!(counts["withoutFileUnmonitored"], 1);
    assert_eq!(counts["withoutFileMonitoringUnknown"], 1);
    assert_eq!(counts["unknown"], 1);
    assert_eq!(counts["includesUnaired"], true);
    assert!(!result.to_string().contains("private"));
}

#[test]
fn movie_monitoring_distinguishes_false_from_unknown() {
    let value = json!({"movies":[
        {"id":1,"hasFile":false,"monitored":false,"isAvailable":true,
            "minimumAvailability":"released","qualityProfileId":3,"path":"private"},
        {"id":2,"monitored":"false","isAvailable":null}
    ]});
    let result = movie_projection(&value, 1);
    let movie = &result["movie"];
    assert_eq!(movie["monitored"], false);
    assert_eq!(movie["hasFile"], false);
    assert_eq!(movie["isAvailable"], true);
    assert_eq!(movie["minimumAvailability"], "released");
    assert_eq!(movie["qualityProfileId"], 3);
    assert!(!result.to_string().contains("private"));
    let unknown = movie_projection(&value, 2);
    assert!(unknown["movie"]["monitored"].is_null());
    assert!(unknown["movie"]["isAvailable"].is_null());
}
