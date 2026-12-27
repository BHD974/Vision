//! Read-only media detail tools used by the Gateway MCP adapter.
use super::*;

#[path = "mcp_media_audio.rs"]
mod audio;
#[path = "mcp_arr_diagnosis.rs"]
mod diagnosis;
#[path = "mcp_inventory.rs"]
pub(super) mod inventory;

#[path = "mcp_media_objectives.rs"]
mod objectives;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MovieArgs {
    pub(super) id: u64,
}

fn movie_projection(value: &Value, id: u64) -> Value {
    let Some(items) = value.get("movies").and_then(Value::as_array) else {
        return json!({"availability":"unavailable","movie":null});
    };
    let Some(movie) = items.iter().find(|item| item["id"].as_u64() == Some(id)) else {
        return json!({"availability":"notFound","movie":null});
    };
    json!({"availability":"confirmed","movie":{
        "id":movie.get("id"),"title":movie.get("title"),"year":movie.get("year"),
        "hasFile":movie.get("hasFile"),"quality":movie.get("quality"),
        "monitored":movie["monitored"].as_bool(),"isAvailable":movie["isAvailable"].as_bool(),
        "qualityProfileId":movie["qualityProfileId"].as_u64(),
        "minimumAvailability":movie.get("minimumAvailability"),"status":movie.get("status"),
        "videoCodec":movie.get("videoCodec"),"videoDynamicRange":movie.get("videoDynamicRange"),
        "videoDynamicRangeType":movie.get("videoDynamicRangeType"),"size":movie.get("size"),
        "edition":movie.get("edition"),"runtime":movie.get("runtime"),
        "tmdbId":movie.get("tmdbId"),"imdbId":movie.get("imdbId"),
        "resolution":movie.get("resolution"),"source":movie.get("source"),
        "videoBitDepth":movie.get("videoBitDepth"),"videoBitrate":movie.get("videoBitrate"),
        "audioCodec":movie.get("audioCodec"),"audioChannels":movie.get("audioChannels"),
        "audioLanguages":movie.get("audioLanguages"),"subtitles":movie.get("subtitles"),
        "technicalMetadataSource":"radarr","missingMetadataMeans":"unknown",
        "audioAssessment":audio::assessment(movie.get("audioLanguages")),
        "operationalDiagnosis":diagnosis::movie(movie)
    },"readOnly":true})
}

pub(super) async fn movie_details_from_catalog(c: Shared, value: &Value, id: u64) -> Value {
    let mut result = movie_projection(value, id);
    if let Some(movie) = value["movies"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["id"].as_u64() == Some(id)))
    {
        result["qualityObjectives"] = objectives::movie_groups(c, movie, id).await;
    }
    result
}

pub(super) async fn movie_details(c: Shared, id: u64) -> Value {
    match tokio::time::timeout(
        std::time::Duration::from_secs(12),
        crate::radarr_catalog::radarr_movies(State(c.clone())),
    )
    .await
    {
        Ok(Ok(Json(value))) => movie_details_from_catalog(c, &value, id).await,
        _ => movie_projection(&Value::Null, id),
    }
}

#[cfg(test)]
#[test]
fn movie_details_select_exact_id_and_omit_private_fields() {
    let value = json!({"movies":[{"id":1,"title":"Alien","videoCodec":"AV1",
        "relativePath":"private.mkv"},{"id":2,"title":"Alien"}]});
    let result = movie_projection(&value, 1);
    assert_eq!(result["movie"]["videoCodec"], "AV1");
    assert!(result["movie"]["audioLanguages"].is_null());
    assert_eq!(result["movie"]["missingMetadataMeans"], "unknown");
    assert!(!result.to_string().contains("private.mkv"));
    assert_eq!(movie_projection(&value, 3)["availability"], "notFound");
    assert_eq!(
        movie_projection(&Value::Null, 1)["availability"],
        "unavailable"
    );
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct EpisodeArgs {
    pub(super) series_id: u64,
    pub(super) episode_id: u64,
}

fn file_projection(file: &Value) -> Value {
    let info = &file["mediaInfo"];
    json!({"id":file.get("id"),"size":file.get("size"),"quality":file.get("quality"),
        "videoCodec":info.get("videoCodec"),"audioCodec":info.get("audioCodec"),
        "resolution":info.get("resolution"),"videoDynamicRange":info.get("videoDynamicRange"),
        "videoBitDepth":info.get("videoBitDepth"),"videoBitrate":info.get("videoBitrate"),
        "audioChannels":info.get("audioChannels"),"audioLanguages":info.get("audioLanguages"),
        "subtitles":info.get("subtitles"),"technicalMetadataSource":"sonarr",
        "missingMetadataMeans":"unknown",
        "audioAssessment":audio::assessment(info.get("audioLanguages")),
        "videoDynamicRangeType":info.get("videoDynamicRangeType")})
}

fn episode_projection(value: &Value, args: &EpisodeArgs) -> Value {
    let Some(episodes) = value.get("episodes").and_then(Value::as_array) else {
        return json!({"availability":"unavailable","episode":null});
    };
    let Some(episode) = episodes.iter().find(|item| {
        item["id"].as_u64() == Some(args.episode_id)
            && item["seriesId"].as_u64() == Some(args.series_id)
    }) else {
        return json!({"availability":"notFound","episode":null});
    };
    let files = series_files(value, args.series_id);
    let file = episode["episodeFileId"]
        .as_u64()
        .and_then(|id| files.get(&id).copied().flatten())
        .map(file_projection);
    json!({"availability":"confirmed","seriesTitle":value.get("title"),
        "episode":{"id":episode.get("id"),"seriesId":args.series_id,
            "title":episode.get("title"),"seasonNumber":episode.get("seasonNumber"),
            "episodeNumber":episode.get("episodeNumber"),"hasFile":episode.get("hasFile"),
            "airDateUtc":episode.get("airDateUtc"),"monitored":episode.get("monitored"),
            "operationalDiagnosis":diagnosis::episode(episode,&value["seriesSummary"],crate::security::session::now())},
        "episodeFilesAvailable":value.get("episodeFilesAvailable"),"file":file,"readOnly":true})
}

pub(super) async fn episode_details(c: Shared, args: EpisodeArgs) -> Value {
    match tokio::time::timeout(
        std::time::Duration::from_secs(12),
        crate::sonarr_catalog::sonarr_episodes(
            axum::extract::Path(args.series_id),
            State(c.clone()),
        ),
    )
    .await
    {
        Ok(Ok(Json(value))) => {
            let mut result = episode_projection(&value, &args);
            if result["availability"] == "confirmed" {
                result["qualityObjectives"] = objectives::episode_groups(c, &value, &result).await;
            }
            result
        }
        _ => episode_projection(&Value::Null, &args),
    }
}

#[cfg(test)]
#[test]
fn episode_details_use_scoped_shared_file_and_hide_raw_metadata() {
    let value = json!({"episodes":[{"id":2,"seriesId":1,"episodeFileId":8},
        {"id":3,"seriesId":1,"episodeFileId":8}],"episodeFilesAvailable":true,
        "episodeFiles":[{"id":8,"seriesId":1,"mediaInfo":{"videoCodec":"AV1","path":"secret"}}]});
    for episode_id in [2, 3] {
        let args = EpisodeArgs {
            series_id: 1,
            episode_id,
        };
        let result = episode_projection(&value, &args);
        assert_eq!(result["file"]["videoCodec"], "AV1");
        assert!(!result.to_string().contains("secret"));
    }
    let args = EpisodeArgs {
        series_id: 2,
        episode_id: 2,
    };
    assert_eq!(
        episode_projection(&value, &args)["availability"],
        "notFound"
    );
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SeriesArgs {
    pub(super) series_id: u64,
    pub(super) season: Option<u64>,
    #[serde(default)]
    pub(super) offset: usize,
}

fn series_files(value: &Value, series_id: u64) -> std::collections::HashMap<u64, Option<&Value>> {
    let mut files = std::collections::HashMap::new();
    for file in value["episodeFiles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|file| file["seriesId"].as_u64() == Some(series_id))
    {
        if let Some(id) = file["id"].as_u64().filter(|id| *id > 0) {
            files
                .entry(id)
                .and_modify(|entry| *entry = None)
                .or_insert(Some(file));
        }
    }
    files
}

fn series_projection(value: &Value, args: &SeriesArgs) -> Value {
    let Some(items) = value.get("episodes").and_then(Value::as_array) else {
        return json!({"availability":"unavailable","episodes":[]});
    };
    let matching = items.iter().filter(|item| {
        item["seriesId"].as_u64() == Some(args.series_id)
            && args
                .season
                .is_none_or(|season| item["seasonNumber"].as_u64() == Some(season))
    });
    let total = matching.clone().count();
    let series = &value["seriesSummary"];
    let now = crate::security::session::now();
    let completeness = diagnosis::series_counts(matching.clone(), series, now);
    let files = series_files(value, args.series_id);
    let episodes: Vec<Value> = matching
        .skip(args.offset)
        .take(50)
        .map(|item| {
            let file = item["episodeFileId"]
                .as_u64()
                .and_then(|id| files.get(&id).copied().flatten())
                .map(file_projection);
            json!({"id":item.get("id"),"title":item.get("title"),"file":file,
                "seasonNumber":item.get("seasonNumber"),"episodeNumber":item.get("episodeNumber"),
                "hasFile":item.get("hasFile"),"monitored":item.get("monitored"),
                "airDateUtc":item.get("airDateUtc"),
                "operationalDiagnosis":diagnosis::episode(item,series,now)})
        })
        .collect();
    let next = args.offset.saturating_add(episodes.len());
    json!({"availability":"confirmed","seriesId":args.series_id,"title":value.get("title"),
        "tvdbId":series["tvdbId"].as_u64(),"seriesType":series.get("seriesType"),
        "monitored":series["monitored"].as_bool(),"status":series.get("status"),
        "qualityProfileId":series["qualityProfileId"].as_u64(),
        "episodeFilesAvailable":value.get("episodeFilesAvailable"),
        "episodes":episodes,"total":total,"offset":args.offset,
        "completeness":completeness,
        "nextOffset":(next < total).then_some(next),"readOnly":true})
}

pub(super) async fn series_details(c: Shared, args: SeriesArgs) -> Value {
    match tokio::time::timeout(
        std::time::Duration::from_secs(12),
        crate::sonarr_catalog::sonarr_episodes(axum::extract::Path(args.series_id), State(c)),
    )
    .await
    {
        Ok(Ok(Json(value))) => series_projection(&value, &args),
        _ => series_projection(&Value::Null, &args),
    }
}

#[cfg(test)]
#[test]
fn series_details_filter_season_and_paginate() {
    let mut episodes: Vec<Value> = (1..=51)
        .map(|id| json!({"id":id,"seriesId":1,"seasonNumber":2,"path":"secret"}))
        .collect();
    episodes.push(json!({"id":52,"seriesId":1,"seasonNumber":1}));
    episodes.push(json!({"id":53,"seriesId":2,"seasonNumber":2}));
    let value = json!({"episodes":episodes});
    let mut args = SeriesArgs {
        series_id: 1,
        season: Some(2),
        offset: 0,
    };
    let result = series_projection(&value, &args);
    assert_eq!(result["total"], 51);
    assert_eq!(result["completeness"]["unknown"], 51);
    assert_eq!(result["completeness"]["withoutFile"], 0);
    assert_eq!(result["nextOffset"], 50);
    assert!(!result.to_string().contains("secret"));
    args.offset = 50;
    let result = series_projection(&value, &args);
    assert_eq!(result["episodes"][0]["id"], 51);
    assert!(result["nextOffset"].is_null());
}

pub(super) fn music_query(args: Value) -> Option<crate::app::lidarr::ArtistQuery> {
    let object = args.as_object()?;
    if object
        .keys()
        .any(|key| !matches!(key.as_str(), "query" | "kind"))
    {
        return None;
    }
    let query = object.get("query")?.as_str()?.trim();
    if query.is_empty() || query.len() > 180 || query.chars().any(char::is_control) {
        return None;
    }
    let kind = match object.get("kind") {
        Some(value) => value.as_str()?,
        None => "artist",
    };
    serde_json::from_value(json!({"query":query,"kind":kind,"preview":false})).ok()
}

fn discovery_projection(value: &Value) -> Value {
    let Some(items) = value.get("results").and_then(Value::as_array) else {
        return json!({"availability":"unavailable","matches":[]});
    };
    let results: Vec<Value> = items
        .iter()
        .take(20)
        .map(|item| {
            let external = item["foreignArtistId"]
                .as_str()
                .filter(|id| !id.trim().is_empty() && !id.chars().any(char::is_control));
            let verified = external.is_some() && item["identityVerified"] == true;
            json!({"artistName":item.get("artistName"),"foreignArtistId":external,
                "matchedTitle":item.get("matchedTitle"),"matchType":item.get("matchType"),
                "deezerArtistId":item["deezerId"].as_u64(),
                "alreadyAdded":item.get("alreadyAdded"),"alreadyAddedScope":"artist",
                "albumOwnershipEstablished":false,
                "identityVerified":verified,"source":item.get("source")})
        })
        .collect();
    json!({"availability":"confirmed","matches":results,"hasMore":items.len()>20,"readOnly":true})
}

pub(super) async fn music_discovery(c: Shared, args: crate::app::lidarr::ArtistQuery) -> Value {
    match tokio::time::timeout(
        std::time::Duration::from_secs(30),
        crate::app::lidarr::search(State(c), axum::extract::Query(args)),
    )
    .await
    {
        Ok(Ok(Json(value))) => discovery_projection(&value),
        _ => discovery_projection(&Value::Null),
    }
}

#[cfg(test)]
#[test]
fn music_discovery_rejects_unknown_arguments_and_redacts_provider_fields() {
    assert!(music_query(json!({"query":"Thriller","kind":"album"})).is_some());
    assert!(music_query(json!({"query":"Thriller","kind":"track"})).is_none());
    assert!(music_query(json!({"query":"Thriller","preview":true})).is_none());
    let result = discovery_projection(&json!({"results":[{"artistName":"Example",
        "identityVerified":false,"alreadyAdded":false,"imageUrl":"private"}]}));
    assert_eq!(result["matches"][0]["identityVerified"], false);
    let name_only = discovery_projection(&json!({"results":[{
        "artistName":"Example","identityVerified":true,"foreignArtistId":" "
    }]}));
    assert_eq!(name_only["matches"][0]["identityVerified"], false);
    assert!(!result.to_string().contains("private"));
}

#[cfg(test)]
#[test]
fn season_files_are_scoped_and_redacted() {
    let duplicate = json!({"episodeFiles":[
        {"seriesId":2,"id":7,"mediaInfo":{"videoCodec":"AV1"}},
        {"seriesId":2,"id":7,"mediaInfo":{"videoCodec":"H264"}}
    ]});
    assert!(series_files(&duplicate, 2)[&7].is_none());
    let data = json!({"episodes":[
        {"seriesId":2,"episodeFileId":7,"seasonNumber":1},
        {"seriesId":2,"episodeFileId":7,"seasonNumber":1}
    ],"episodeFiles":[
        {"seriesId":2,"id":7,"mediaInfo":{"videoCodec":"AV1","audioLanguages":"fra"}},
        {"seriesId":3,"id":7,"mediaInfo":{"videoCodec":"other","path":"secret"}}
    ]});
    let args = SeriesArgs {
        series_id: 2,
        season: Some(1),
        offset: 0,
    };
    let result = series_projection(&data, &args);
    for episode in result["episodes"].as_array().unwrap() {
        assert_eq!(episode["file"]["videoCodec"], "AV1");
        assert_eq!(episode["file"]["audioAssessment"]["french"], true);
    }
    assert!(!result.to_string().contains("secret"));
}

#[cfg(test)]
#[path = "mcp_arr_monitoring_tests.rs"]
mod monitoring_tests;
