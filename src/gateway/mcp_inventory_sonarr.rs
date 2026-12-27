//! One Sonarr series per request, bounded by the same page limits as Radarr.
use super::*;

fn series_page(
    value: &Value,
    id: u64,
    filters: &Filters,
    settings: Option<&crate::objectives::SonarrObjectives>,
) -> Option<Value> {
    let episodes = value["episodes"].as_array()?;
    let files = series_files(value, id);
    let mut present: Vec<_> = episodes
        .iter()
        .filter(|e| e["seriesId"] == id && e["hasFile"] == true)
        .filter_map(|e| Some((e["id"].as_u64().filter(|n| *n > 0)?, e)))
        .collect();
    present.sort_unstable_by_key(|(key, _)| *key);
    let total = present.len();
    let mut rows = Vec::new();
    let mut scanned = 0;
    let mut unresolved = 0;
    for (key, episode) in present.into_iter().skip(filters.offset).take(SCAN_LIMIT) {
        scanned += 1;
        let file = episode["episodeFileId"]
            .as_u64()
            .and_then(|n| files.get(&n).copied().flatten())
            .map(file_projection)
            .unwrap_or_default();
        if file.is_null() {
            unresolved += 1;
        }
        let goals = settings
            .map(|s| objectives::evaluate_episode(s, value, episode, &file))
            .unwrap_or_default();
        let assessment = &goals["assessment"];
        let status = assessment["status"].as_str().unwrap_or("unknown");
        if !filters.accepts(&file, &file["audioAssessment"], assessment) {
            continue;
        }
        rows.push(json!({
            "episodeId":key,"seasonNumber":episode["seasonNumber"],
            "episodeNumber":episode["episodeNumber"],"fileId":file["id"],
            "quality":file["quality"],"videoCodec":file["videoCodec"],
            "audioAssessment":file["audioAssessment"],"objective":status,
            "scoreSource":"visionObjectives","score":assessment["score"],"maximum":assessment["maximum"]
        }));
        if rows.len() == PAGE_SIZE {
            break;
        }
    }
    let next = filters.offset.saturating_add(scanned);
    let cursor = if next < total {
        Some(json!({"seriesId":id,"offset":next}))
    } else {
        None
    };
    Some(
        json!({"source":"sonarr","scope":"episodesWithFileAndId","seriesId":id,
        "title":value["title"],"totalEpisodesWithFile":total,"offset":filters.offset,
        "scanned":scanned,"matches":rows,"nextPage":cursor,"metadataOnly":true,
        "unresolvedFilesOnPage":unresolved,"readOnly":true,"snapshotStable":false,
        "availability":if unresolved == 0 {"confirmed"} else {"partial"}}),
    )
}

pub(super) async fn scan(c: Shared, filters: &Filters) -> Option<Value> {
    let (id, following) = if let Some(id) = filters.series_id {
        (id, None)
    } else {
        let Json(catalog) = crate::sonarr_catalog::sonarr_series(State(c.clone()))
            .await
            .ok()?;
        let mut ids: Vec<_> = catalog["series"]
            .as_array()?
            .iter()
            .filter_map(|s| s["id"].as_u64().filter(|id| *id > 0))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        let index = filters.series_offset.unwrap_or_default();
        let Some(&id) = ids.get(index) else {
            return Some(
                json!({"source":"sonarr","matches":[],"availability":"confirmed",
                "totalSeries":ids.len(),"nextPage":null,"readOnly":true}),
            );
        };
        (id, (index + 1 < ids.len()).then_some(index + 1))
    };
    let (data, settings) = tokio::join!(
        crate::sonarr_catalog::sonarr_episodes(axum::extract::Path(id), State(c.clone())),
        crate::objectives::read_sonarr_objectives(&c)
    );
    let mut result = match data {
        Ok(Json(value)) => series_page(&value, id, filters, settings.ok().as_ref())?,
        Err(_) => json!({"availability":"unavailable","source":"sonarr","seriesId":id,
            "reason":"seriesUnavailable","matches":[],"nextPage":null}),
    };
    if result["nextPage"].is_null() {
        if let Some(index) = following {
            result["nextPage"] = json!({"seriesOffset":index,"offset":0});
        }
    } else if filters.series_id.is_none() {
        result["nextPage"] = json!({"seriesOffset":filters.series_offset.unwrap_or_default(),
            "offset":result["nextPage"]["offset"]});
    }
    Some(result)
}

#[cfg(test)]
#[test]
fn shared_files_preserve_episode_counts_and_unknown_audio() {
    let data = json!({"episodes":[
        {"id":1,"seriesId":2,"hasFile":true,"episodeFileId":4},
        {"id":2,"seriesId":2,"hasFile":true,"episodeFileId":4},
        {"id":3,"seriesId":2,"hasFile":true,"episodeFileId":5}
    ],"episodeFiles":[
        {"id":4,"seriesId":2,"mediaInfo":{"audioLanguages":"eng","videoCodec":"HEVC"}},
        {"id":5,"seriesId":1,"mediaInfo":{"audioLanguages":"eng"}}
    ]});
    let filters = Filters {
        french: Some(Evidence::Absent),
        ..Default::default()
    };
    let result = series_page(&data, 2, &filters, None).unwrap();
    assert_eq!(result["availability"], "partial");
    assert_eq!(result["scanned"], 3);
    assert_eq!(result["matches"].as_array().unwrap().len(), 2);
    assert_eq!(result["unresolvedFilesOnPage"], 1);
    let mut conflicting = data;
    conflicting["episodeFiles"][1] = json!({"id":4,"seriesId":2});
    let report = series_page(&conflicting, 2, &filters, None).unwrap();
    assert_eq!(report["unresolvedFilesOnPage"], 3);
    assert_eq!(report["matches"], json!([]));
}

#[cfg(test)]
#[test]
fn variant_filter_resumes_after_an_empty_sonarr_page() {
    let episodes: Vec<_> = (1..=201)
        .rev()
        .map(|id| {
            let file = if id == 201 { 5 } else { 4 };
            json!({"id":id,"seriesId":2,"hasFile":true,"episodeFileId":file})
        })
        .collect();
    let data = json!({"episodes":episodes,"episodeFiles":[
        {"id":4,"seriesId":2,"mediaInfo":{"audioLanguages":"fra/eng"}},
        {"id":5,"seriesId":2,"mediaInfo":{"audioLanguages":"VFQ/eng"}}
    ]});
    let mut filters = Filters {
        vfq: Some(Evidence::Present),
        series_id: Some(2),
        source: Source::Sonarr,
        ..Default::default()
    };
    let first = series_page(&data, 2, &filters, None).unwrap();
    assert_eq!(first["matches"], json!([]));
    assert_eq!(first["nextPage"], json!({"seriesId":2,"offset":200}));
    filters.offset = 200;
    let last = series_page(&data, 2, &filters, None).unwrap();
    assert!(last["nextPage"].is_null());
    let row = &last["matches"][0];
    assert_eq!(row["episodeId"], 201);
    assert_eq!(row["audioAssessment"]["source"], "arrMediaInfo");
    assert_eq!(row["scoreSource"], "visionObjectives");
    assert!(row["score"].is_null());
}
