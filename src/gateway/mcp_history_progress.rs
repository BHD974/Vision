//! Compare confirmed personal episode evidence with current Sonarr metadata.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const PAGE_SIZE: usize = 500;

fn episode_keys(value: &Value) -> BTreeSet<(u64, u64)> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|pair| Some((pair[0].as_u64()?, pair[1].as_u64()?)))
        .collect()
}

const MAX_SEASONS: usize = 100;

#[derive(Default)]
struct Season {
    listed: usize,
    completed: usize,
    observed_only: usize,
}

fn reconciled(value: &Value, id: u64, seasons: &BTreeMap<u64, Season>) -> bool {
    let Some(inventory) = value["seasonInventory"].as_array() else {
        return false;
    };
    let summary = &value["seriesSummary"];
    let mut seen = BTreeSet::new();
    value["inventoryScoped"] == true
        && summary["id"] == id
        && summary["seasonCount"] == inventory.len()
        && inventory.len() == seasons.len()
        && inventory.iter().all(|row| {
            let Some(number) = row["seasonNumber"].as_u64() else {
                return false;
            };
            seen.insert(number)
                && seasons
                    .get(&number)
                    .is_some_and(|s| row["totalEpisodeCount"] == s.listed)
        })
}

fn progress(
    value: &Value,
    id: u64,
    keys: &BTreeSet<(u64, u64)>,
    completed: &BTreeSet<(u64, u64)>,
    observed: &BTreeSet<(u64, u64)>,
    ambiguous: bool,
) -> Value {
    let mut seasons = BTreeMap::<u64, Season>::new();
    let mut regular = 0usize;
    let mut finished = 0usize;
    for key in keys {
        let season = seasons.entry(key.0).or_default();
        let done = completed.contains(key);
        season.listed += 1;
        season.completed += usize::from(done);
        season.observed_only += usize::from(!done && observed.contains(key));
        if key.0 > 0 {
            regular += 1;
            finished += usize::from(done);
        }
    }
    let verified = !ambiguous && reconciled(value, id, &seasons);
    let all = !ambiguous && regular > 0 && regular == finished;
    let ended = value["seriesSummary"]["status"] == "ended";
    let truncated = seasons.len() > MAX_SEASONS;
    let details: Vec<_> = seasons
        .into_iter()
        .take(MAX_SEASONS)
        .map(|(number, season)| {
            let done = !ambiguous && season.listed == season.completed;
            json!({"seasonNumber":number,"specials":number==0,"listed":season.listed,
                "completed":season.completed,"observedOnly":season.observed_only,
                "unknown":season.listed-season.completed-season.observed_only,
                "allListedEpisodesCompleted":done,"catalogueSeasonCovered":verified && done})
        })
        .collect();
    json!({"regularEpisodes":regular,"completedRegularEpisodes":finished,
        "seasons":details,"seasonsTruncated":truncated,"ambiguousInventory":ambiguous,
        "allListedRegularEpisodesCompleted":all,"inventoryReconciled":verified,
        "seriesEndedReported":ended,"regularRunCompleted":all && verified && ended,
        "specialsIncludedInRegularRun":false})
}

fn project(value: &Value, group: &Value, id: u64, page: u64) -> Value {
    let Some(episodes) = value["episodes"].as_array() else {
        return json!({"availability":"unavailable","episodes":[]});
    };
    let completed = episode_keys(&group["completedEpisodes"]);
    let observed = episode_keys(&group["observedEpisodes"]);
    let mut rows = Vec::new();
    let mut keys = BTreeSet::new();
    let mut ambiguous = false;
    for episode in episodes {
        if episode["seriesId"].as_u64() != Some(id) {
            ambiguous |= episode["seriesId"].as_u64().is_none();
            continue;
        }
        let (Some(season), Some(number)) = (
            episode["seasonNumber"].as_u64(),
            episode["episodeNumber"].as_u64(),
        ) else {
            ambiguous = true;
            continue;
        };
        if !keys.insert((season, number)) || number == 0 {
            ambiguous = true;
        }
        rows.push(((season, number), episode));
    }
    let evidence = progress(value, id, &keys, &completed, &observed, ambiguous);
    rows.sort_by_key(|(key, _)| *key);
    let total = rows.len();
    let offset = (page as usize).saturating_mul(PAGE_SIZE);
    let mut result = Vec::new();
    for (key, episode) in rows.into_iter().skip(offset).take(PAGE_SIZE) {
        let status = if completed.contains(&key) {
            "completed"
        } else if observed.contains(&key) {
            "observed"
        } else {
            "unknown"
        };
        result.push(json!({"seasonNumber":key.0,"episodeNumber":key.1,
            "title":episode.get("title"),"hasFile":episode.get("hasFile"),
            "airDateUtc":episode.get("airDateUtc"),"personalStatus":status}));
    }
    let more = offset.saturating_add(result.len()) < total;
    json!({"availability":"partial","seriesId":id,"episodes":result,
        "total":total,"truncated":total>PAGE_SIZE,"absenceProvesUnwatched":false,
        "page":page,"nextPage":more.then_some(page.saturating_add(1)),
        "lastEventUtc":group["lastEventUtc"],"catalogueProgress":evidence,
        "seriesCompletionEstablished":evidence["regularRunCompleted"],"readOnly":true})
}

pub(super) async fn compare(c: &Shared, groups: &[Value], id: u64, page: u64) -> Value {
    let Some(group) = groups
        .iter()
        .find(|group| group["kind"] == "series" && group["catalogueId"].as_u64() == Some(id))
    else {
        return json!({"availability":"unknown","reason":"noConfirmedPersonalSeriesEvidence"});
    };
    match tokio::time::timeout(
        std::time::Duration::from_secs(12),
        crate::sonarr_catalog::sonarr_episodes(axum::extract::Path(id), State(c.clone())),
    )
    .await
    {
        Ok(Ok(Json(value))) => project(&value, group, id, page),
        _ => project(&Value::Null, group, id, page),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_uses_all_catalogue_pages_and_separates_specials() {
        let mut episodes: Vec<_> = (1..=501)
            .map(|n| json!({"seriesId":7,"seasonNumber":1,"episodeNumber":n}))
            .collect();
        episodes.push(json!({"seriesId":7,"seasonNumber":0,"episodeNumber":1}));
        episodes.push(json!({"seriesId":8,"seasonNumber":1,"episodeNumber":502}));
        let catalogue = json!({"episodes":episodes});
        let mut completed: Vec<_> = (1..=500).map(|n| [1, n]).collect();
        let group = json!({"completedEpisodes":completed,"observedEpisodes":[[1,501]]});
        let first = project(&catalogue, &group, 7, 0);
        let last = project(&catalogue, &group, 7, 1);
        let evidence = &first["catalogueProgress"];
        assert_eq!(evidence, &last["catalogueProgress"]);
        assert_eq!(evidence["regularEpisodes"], 501);
        assert_eq!(evidence["completedRegularEpisodes"], 500);
        assert_eq!(evidence["allListedRegularEpisodesCompleted"], false);
        assert_eq!(evidence["seasons"][0]["seasonNumber"], 0);
        assert_eq!(evidence["seasons"][1]["observedOnly"], 1);
        completed.push([1, 501]);
        let complete = json!({"completedEpisodes":completed});
        let result = project(&catalogue, &complete, 7, 0);
        let evidence = &result["catalogueProgress"];
        assert_eq!(evidence["allListedRegularEpisodesCompleted"], true);
        assert_eq!(evidence["seasons"][0]["allListedEpisodesCompleted"], false);
        assert_eq!(evidence["seasons"][1]["allListedEpisodesCompleted"], true);
        assert_eq!(result["seriesCompletionEstablished"], false);
    }

    #[test]
    fn only_a_reconciled_ended_series_can_establish_regular_completion() {
        let group = json!({"completedEpisodes":[[1,1],[1,2]]});
        let mut inventory = json!({
            "seriesSummary":{"id":7,"status":"ended","seasonCount":1},
            "inventoryScoped":true,
            "seasonInventory":[{"seasonNumber":1,"totalEpisodeCount":2}],
            "episodes":[
                {"seriesId":7,"seasonNumber":1,"episodeNumber":1},
                {"seriesId":7,"seasonNumber":1,"episodeNumber":2}
            ]
        });
        let result = project(&inventory, &group, 7, 0);
        assert_eq!(result["seriesCompletionEstablished"], true);
        inventory["seriesSummary"]["status"] = json!("continuing");
        let result = project(&inventory, &group, 7, 0);
        assert_eq!(result["seriesCompletionEstablished"], false);
        assert_eq!(result["catalogueProgress"]["inventoryReconciled"], true);
        inventory["seriesSummary"]["status"] = json!("ended");
        inventory["seasonInventory"][0]["totalEpisodeCount"] = json!(3);
        let result = project(&inventory, &group, 7, 0);
        assert_eq!(result["seriesCompletionEstablished"], false);
        assert_eq!(result["catalogueProgress"]["inventoryReconciled"], false);
    }

    #[test]
    fn ambiguous_episode_inventory_never_establishes_completion() {
        let group = json!({"completedEpisodes":[[1,1],[1,1],[2,1]]});
        let episode = json!({"seriesId":1,"seasonNumber":1,"episodeNumber":1});
        for episodes in [
            json!([]),
            json!([episode, episode]),
            json!([episode,{"seriesId":1,"seasonNumber":1}]),
            json!([episode,{"seasonNumber":1,"episodeNumber":2}]),
        ] {
            let result = project(&json!({"episodes":episodes}), &group, 1, 0);
            let evidence = &result["catalogueProgress"];
            assert_eq!(evidence["allListedRegularEpisodesCompleted"], false);
            assert!(evidence["completedRegularEpisodes"].as_u64().unwrap() <= 1);
            assert_eq!(result["seriesCompletionEstablished"], false);
        }
    }

    #[test]
    fn long_series_preserve_page_boundaries_in_episode_order() {
        let episodes: Vec<_> = (1..=501)
            .rev()
            .map(|n| json!({"seriesId":1,"seasonNumber":1,"episodeNumber":n}))
            .collect();
        let data = json!({"episodes":episodes});
        let group = json!({"observedEpisodes":[[1,501]]});
        let first = project(&data, &group, 1, 0);
        let last = project(&data, &group, 1, 1);
        assert_eq!(first["nextPage"], 1);
        assert_eq!(first["episodes"][499]["episodeNumber"], 500);
        assert_eq!(last["episodes"].as_array().unwrap().len(), 1);
        assert_eq!(last["episodes"][0]["episodeNumber"], 501);
        assert_eq!(last["episodes"][0]["personalStatus"], "observed");
        assert!(last["nextPage"].is_null());
        assert_eq!(last["seriesCompletionEstablished"], false);
    }

    #[test]
    fn absence_is_unknown_and_other_series_is_excluded() {
        let group = json!({"completedEpisodes":[[1,1]],"observedEpisodes":[[1,1],[1,2]]});
        let value = json!({"episodes":[
            {"seriesId":1,"seasonNumber":1,"episodeNumber":1},
            {"seriesId":1,"seasonNumber":1,"episodeNumber":2},
            {"seriesId":1,"seasonNumber":1,"episodeNumber":3},
            {"seriesId":2,"seasonNumber":1,"episodeNumber":4}
        ]});
        let result = project(&value, &group, 1, 0);
        assert_eq!(result["total"], 3);
        assert_eq!(result["episodes"][0]["personalStatus"], "completed");
        assert_eq!(result["episodes"][1]["personalStatus"], "observed");
        assert_eq!(result["episodes"][2]["personalStatus"], "unknown");
    }
}
