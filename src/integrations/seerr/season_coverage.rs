use super::*;

pub(super) fn season_coverage(item: &Value, seasons: &[Value]) -> bool {
    let Some(rows) = item["seasons"].as_array() else {
        return false;
    };
    let mut seen = std::collections::BTreeSet::new();
    !rows.is_empty()
        && rows.len() == seasons.len()
        && seasons.iter().all(|row| {
            row["seasonNumber"]
                .as_u64()
                .is_some_and(|n| n > 0 && seen.insert(n))
        })
}

#[test]
fn incomplete_or_repeated_seasons_cannot_establish_coverage() {
    let mut data = json!({"id":1,"type":"tv","media":{"tmdbId":7}});
    for rows in [
        json!([]),
        json!([{"seasonNumber":1},{}]),
        json!([{"seasonNumber":1},{"seasonNumber":1}]),
    ] {
        data["seasons"] = rows;
        let item = project_request(&data).unwrap();
        assert_eq!(item["seasonCoverageKnown"], false);
    }
    data["seasons"] = json!([{"seasonNumber":2,"private":"secret"}]);
    let item = project_request(&data).unwrap();
    assert_eq!(item["seasonCoverageKnown"], true);
    assert!(!item.to_string().contains("secret"));
}
