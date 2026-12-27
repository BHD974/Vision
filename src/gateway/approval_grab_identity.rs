//! Accept provider-mapped IDs only when every other supplied association agrees.
use serde_json::Value;

fn exact(row: &Value, fields: &[&str], expected: u64) -> bool {
    let mut found = false;
    for field in fields {
        if let Some(value) = row.get(*field).filter(|v| !v.is_null()) {
            if value.as_u64() != Some(expected) {
                return false;
            }
            found = true;
        }
    }
    found
}

/// Checks all supplied associations for a single delegated media target.
pub(crate) fn matches(row: &Value, parent: u64, child: u64) -> bool {
    if child == 0 {
        return exact(row, &["movieId", "mappedMovieId"], parent);
    }
    if !exact(row, &["seriesId", "mappedSeriesId"], parent)
        || row.get("fullSeason").is_some_and(|value| value != false)
    {
        return false;
    }
    for key in [
        "seasonNumbers",
        "episodeNumbers",
        "absoluteEpisodeNumbers",
        "mappedEpisodeNumbers",
        "mappedAbsoluteEpisodeNumbers",
    ] {
        if row[key].is_null() {
            continue;
        }
        let Some(numbers) = row[key].as_array() else {
            return false;
        };
        if numbers.len() > 1 || numbers.iter().any(|number| !number.is_u64()) {
            return false;
        }
    }
    let mut found = false;
    if !row["episodeId"].is_null() {
        if row["episodeId"] != child {
            return false;
        }
        found = true;
    }
    for field in ["episodeIds", "mappedEpisodeInfo"] {
        if row[field].is_null() {
            continue;
        }
        let Some([item]) = row[field].as_array().map(Vec::as_slice) else {
            return false;
        };
        let id = if field == "episodeIds" {
            item
        } else {
            if item.get("seriesId").is_some_and(|id| id != parent) {
                return false;
            }
            &item["id"]
        };
        if id.as_u64() != Some(child) {
            return false;
        }
        found = true;
    }
    found
}

fn number_matches(value: &Value, expected: &Value) -> bool {
    value.is_null() || (expected.is_u64() && value == expected)
}

fn numbers_match(value: &Value, expected: &Value) -> bool {
    value.is_null()
        || value.as_array().is_some_and(|numbers| {
            numbers.is_empty()
                || (numbers.len() == 1 && expected.is_u64() && numbers[0] == *expected)
        })
}

/// Compare mapped numbers to the verified episode and parsed numbers to
/// canonical or explicitly verified scene numbering.
pub(crate) fn matches_episode_numbers(row: &Value, episode: &Value) -> bool {
    let season = &episode["seasonNumber"];
    let number = &episode["episodeNumber"];
    let absolute = &episode["absoluteEpisodeNumber"];
    let mapped = &row["mappedEpisodeInfo"][0];
    if !number_matches(&row["mappedSeasonNumber"], season)
        || !numbers_match(&row["mappedEpisodeNumbers"], number)
        || !numbers_match(&row["mappedAbsoluteEpisodeNumbers"], absolute)
        || !number_matches(&mapped["seasonNumber"], season)
        || !number_matches(&mapped["episodeNumber"], number)
        || !number_matches(&mapped["absoluteEpisodeNumber"], absolute)
    {
        return false;
    }
    let parsed = |s: &Value, n: &Value, a: &Value| {
        let single_season = &row["seasonNumber"];
        let unspecified = single_season.as_i64() == Some(-1)
            && (row["seasonNumbers"].is_null()
                || row["seasonNumbers"].as_array().is_some_and(Vec::is_empty));
        (unspecified || number_matches(single_season, s))
            && numbers_match(&row["seasonNumbers"], s)
            && numbers_match(&row["episodeNumbers"], n)
            && numbers_match(&row["absoluteEpisodeNumbers"], a)
    };
    parsed(season, number, absolute)
        || (episode["unverifiedSceneNumbering"] == false
            && parsed(
                &episode["sceneSeasonNumber"],
                &episode["sceneEpisodeNumber"],
                &episode["sceneAbsoluteEpisodeNumber"],
            ))
}

#[test]
fn numbering_must_match_canonical_or_verified_scene_identity() {
    use serde_json::json;
    let episode = json!({"seasonNumber":1,"episodeNumber":2,"absoluteEpisodeNumber":12,
        "sceneSeasonNumber":3,"sceneEpisodeNumber":4,"sceneAbsoluteEpisodeNumber":14,
        "unverifiedSceneNumbering":false});
    let row = json!({"seasonNumber":1,"seasonNumbers":[1],"episodeNumbers":[2],
        "absoluteEpisodeNumbers":[12],"mappedSeasonNumber":1,"mappedEpisodeNumbers":[2],
        "mappedAbsoluteEpisodeNumbers":[12],"mappedEpisodeInfo":[{"id":7,"seasonNumber":1}]});
    assert!(matches_episode_numbers(&row, &episode));
    for field in [
        "seasonNumbers",
        "episodeNumbers",
        "absoluteEpisodeNumbers",
        "mappedEpisodeNumbers",
        "mappedAbsoluteEpisodeNumbers",
    ] {
        let mut changed = row.clone();
        changed[field] = json!([99]);
        assert!(!matches_episode_numbers(&changed, &episode));
    }
    let mut scene = row.clone();
    scene["seasonNumber"] = json!(3);
    scene["seasonNumbers"] = json!([3]);
    scene["episodeNumbers"] = json!([4]);
    scene["absoluteEpisodeNumbers"] = json!([14]);
    assert!(matches_episode_numbers(&scene, &episode));
    let mut unverified = episode.clone();
    unverified["unverifiedSceneNumbering"] = json!(true);
    assert!(!matches_episode_numbers(&scene, &unverified));
    scene["mappedSeasonNumber"] = json!(3);
    assert!(!matches_episode_numbers(&scene, &episode));
    assert!(matches_episode_numbers(
        &json!({"seasonNumber":-1,"seasonNumbers":[],"absoluteEpisodeNumbers":[12]}),
        &episode
    ));
}

#[test]
fn mapped_ids_never_override_contradictions_or_allow_packs() {
    use serde_json::json;
    assert!(matches(&json!({"mappedMovieId":7}), 7, 0));
    assert!(!matches(&json!({"movieId":8,"mappedMovieId":7}), 7, 0));
    let mut row = json!({"mappedSeriesId":3,"mappedEpisodeInfo":[{"id":7}]});
    assert!(matches(&row, 3, 7));
    assert!(!matches(&row, 3, 8));
    row["mappedEpisodeInfo"][0]["seriesId"] = json!(4);
    assert!(!matches(&row, 3, 7));
    row["mappedEpisodeInfo"][0]["seriesId"] = json!(3);
    assert!(matches(&row, 3, 7));
    row["episodeIds"] = json!([7, 8]);
    assert!(!matches(&row, 3, 7));
    row["episodeIds"] = json!([7]);
    for value in [json!([1, 2]), json!(["2"]), json!(2)] {
        row["episodeNumbers"] = value;
        assert!(!matches(&row, 3, 7));
    }
    row["episodeNumbers"] = json!([2]);
    assert!(matches(&row, 3, 7));
    row["fullSeason"] = json!(true);
    assert!(!matches(&row, 3, 7));
}
