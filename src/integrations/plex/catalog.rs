use super::client::{probe, read};
use super::history_art::{music_identity, playback_type};
use super::*;

pub(super) fn libraries(data: &Value) -> Result<Value, ApiError> {
    let container = data
        .get("MediaContainer")
        .and_then(Value::as_object)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Bibliothèques Plex invalides"))?;
    let empty = Vec::new();
    let sections = match container.get("Directory") {
        Some(v) => v
            .as_array()
            .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Bibliothèques Plex invalides"))?,
        None if container.get("size").and_then(Value::as_u64) == Some(0) => &empty,
        None => {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Bibliothèques Plex absentes",
            ))
        }
    };
    let items: Vec<Value> = sections
        .iter()
        .filter_map(|v| {
            let key = v.get("key")?.as_str()?;
            if key.is_empty() || !key.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(
                json!({"id":key,"title":v.get("title").and_then(Value::as_str),
            "type":v.get("type").and_then(Value::as_str)}),
            )
        })
        .collect();
    if items.len() != sections.len() {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Identifiants de bibliothèques Plex invalides",
        ));
    }
    Ok(json!(items))
}

pub(super) fn sessions(data: &Value) -> Result<Value, ApiError> {
    let container = data
        .get("MediaContainer")
        .and_then(Value::as_object)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Sessions Plex invalides"))?;
    let empty = Vec::new();
    let items = match container.get("Metadata") {
        Some(v) => v
            .as_array()
            .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Sessions Plex invalides"))?,
        None if container.get("size").and_then(Value::as_u64) == Some(0) => &empty,
        None => return Err(error(StatusCode::BAD_GATEWAY, "Sessions Plex absentes")),
    };
    let projected: Vec<Value> = items
        .iter()
        .map(|v| {
            let duration = v.get("duration").and_then(Value::as_u64);
            let offset = v.get("viewOffset").and_then(Value::as_u64);
            let progress = match (duration, offset) {
                (Some(d), Some(o)) if d > 0 => {
                    Some((o as f64 / d as f64 * 100.0).clamp(0.0, 100.0))
                }
                _ => None,
            };
            let media = v.get("Media").and_then(Value::as_array).and_then(|a| {
                a.iter()
                    .find(|m| {
                        m.get("selected").and_then(Value::as_bool) == Some(true)
                            || m.get("selected").and_then(Value::as_u64) == Some(1)
                    })
                    .or_else(|| if a.len() == 1 { a.first() } else { None })
            });
            let part = media
                .and_then(|m| m.get("Part"))
                .and_then(Value::as_array)
                .and_then(|a| {
                    a.iter()
                        .find(|p| {
                            p.get("selected").and_then(Value::as_bool) == Some(true)
                                || p.get("selected").and_then(Value::as_u64) == Some(1)
                        })
                        .or_else(|| if a.len() == 1 { a.first() } else { None })
                });
            let decision = |key: &str| {
                v.get("TranscodeSession")
                    .and_then(|t| t.get(key))
                    .and_then(Value::as_str)
                    .or_else(|| part.and_then(|p| p.get(key)).and_then(Value::as_str))
            };
            let video = decision("videoDecision");
            let audio = decision("audioDecision");
            let overall = part.and_then(|p| p.get("decision")).and_then(Value::as_str);
            let mode = if [video, audio, overall].contains(&Some("transcode")) {
                "transcode"
            } else if [video, audio, overall]
                .iter()
                .any(|x| matches!(*x, Some("copy" | "directstream")))
            {
                "direct_stream"
            } else if overall == Some("directplay")
                || (video == Some("directplay") && audio == Some("directplay"))
            {
                "direct_play"
            } else {
                "unknown"
            };
            json!({"title":v.get("title").and_then(Value::as_str),
            "series":v.get("grandparentTitle").and_then(Value::as_str),
            "user":v.pointer("/User/title").and_then(Value::as_str),
            "player":v.pointer("/Player/title").and_then(Value::as_str),
            "playerProduct":v.pointer("/Player/product").and_then(Value::as_str),
            "state":v.pointer("/Player/state").and_then(Value::as_str),
            "progress":progress,"mode":mode,"videoDecision":video,"audioDecision":audio,
            "posterId":history_poster_id(v),
            "type":playback_type(v),
            "album":music_identity(v).0,"artist":music_identity(v).1,
            "bandwidthKbps":v.pointer("/Session/bandwidth").and_then(Value::as_u64)})
        })
        .collect();
    Ok(json!({"sessions":projected}))
}

pub(crate) async fn active_sessions(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = c.plex.read().await.clone();
    let Some(s) = settings else {
        return Ok(Json(json!({"configured":false,"sessions":[]})));
    };
    let mut result = sessions(&read(&s, "/status/sessions", c.network_policy).await?)?;
    result["configured"] = json!(true);
    Ok(Json(result))
}

pub(super) fn inventory(data: &Value, offset: u64) -> Result<Value, ApiError> {
    let c = data
        .get("MediaContainer")
        .and_then(Value::as_object)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Inventaire Plex invalide"))?;
    let empty = Vec::new();
    let items = match c.get("Metadata") {
        Some(v) => v
            .as_array()
            .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Inventaire Plex invalide"))?,
        None if c.get("size").and_then(Value::as_u64) == Some(0) => &empty,
        None => return Err(error(StatusCode::BAD_GATEWAY, "Inventaire Plex absent")),
    };
    if items.len() > 50 {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Pagination Plex non respectée",
        ));
    }
    let projected: Vec<Value> = items.iter().map(|v| {
        let ids: Vec<&str> = v.get("Guid").and_then(Value::as_array).into_iter().flatten()
            .filter_map(|g|g.get("id").and_then(Value::as_str))
            .filter(|id| ["tmdb://","tvdb://","imdb://"].iter().any(|p|id.starts_with(p))).collect();
        let media: Vec<Value> = v.get("Media").and_then(Value::as_array).into_iter().flatten().map(|m|json!({
            "resolution":m.get("videoResolution"),"videoCodec":m.get("videoCodec"),
            "audioCodec":m.get("audioCodec"),"container":m.get("container"),
            "parts":m.get("Part").and_then(Value::as_array).map(|a|a.iter().map(|p|json!({"size":p.get("size")})).collect::<Vec<_>>())
        })).collect();
        let tags = |key: &str| {
            v.get(key).and_then(Value::as_array).into_iter().flatten()
                .filter_map(|entry| entry.get("tag").and_then(Value::as_str))
                .filter(|tag| !tag.trim().is_empty() && tag.chars().count() <= 256)
                .take(32).collect::<Vec<_>>()
        };
        json!({"id":v.get("ratingKey"),"title":inventory_title(v),"edition":super::movie_edition(v),"type":v.get("type"),"posterId":history_poster_id(v),
            "album":music_identity(v).0,"artist":music_identity(v).1,
            "duration":v.get("duration").and_then(Value::as_u64),
            "series":v.get("grandparentTitle").and_then(Value::as_str).filter(|s| s.chars().count() <= 256),
            "libraryId":v.get("librarySectionID").and_then(|id| id.as_u64().or_else(|| id.as_str()?.parse().ok())),
            "genres":tags("Genre"),"collections":tags("Collection"),
            "year":v.get("year"),"index":v.get("index"),"parentIndex":v.get("parentIndex"),"summary":v.get("summary"),"addedAt":v.get("addedAt"),
            "viewCount":v.get("viewCount"),"leafCount":v.get("leafCount"),"viewedLeafCount":v.get("viewedLeafCount"),"lastViewedAt":v.get("lastViewedAt"),"externalIds":ids,"media":media})
    }).collect();
    Ok(
        json!({"items":projected,"offset":offset,"total":c.get("totalSize").and_then(Value::as_u64),
        "nextOffset":if items.len()==50 {Some(offset+50)} else {None}}),
    )
}

fn inventory_title(item: &Value) -> Value {
    let title = item["title"].as_str();
    if let (Some("season"), Some(title), Some(series)) =
        (item["type"].as_str(), title, item["parentTitle"].as_str())
    {
        if !series.trim().is_empty() && !title.trim().is_empty() && !title.starts_with(series) {
            return json!(format!("{series} — {title}"));
        }
    }
    item["title"].clone()
}

pub(crate) async fn children(
    State(c): State<Shared>,
    Path((id, offset)): Path<(u64, u64)>,
) -> Result<Json<Value>, ApiError> {
    if id == 0 || offset > 10_000_000 || offset % 50 != 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Pagination Plex invalide"));
    }
    let s = c
        .plex
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Plex non configuré"))?;
    let path=format!("/library/metadata/{}/children?X-Plex-Container-Start={}&X-Plex-Container-Size=50&includeGuids=1",id,offset);
    Ok(Json(inventory(
        &read(&s, &path, c.network_policy).await?,
        offset,
    )?))
}
pub(crate) async fn library_inventory(
    State(c): State<Shared>,
    Path((section, offset)): Path<(u64, u64)>,
) -> Result<Json<Value>, ApiError> {
    if section == 0 || offset > 10_000_000 || offset % 50 != 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Pagination Plex invalide"));
    }
    let s = c
        .plex
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Plex non configuré"))?;
    let path=format!("/library/sections/{}/all?X-Plex-Container-Start={}&X-Plex-Container-Size=50&includeGuids=1",section,offset);
    Ok(Json(inventory(
        &read(&s, &path, c.network_policy).await?,
        offset,
    )?))
}

pub(super) fn history(data: &Value, offset: u64) -> Result<Value, ApiError> {
    let c = data
        .get("MediaContainer")
        .and_then(Value::as_object)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Historique Plex invalide"))?;
    let empty = Vec::new();
    let items = match c.get("Metadata") {
        Some(v) => v
            .as_array()
            .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Historique Plex invalide"))?,
        None if c.get("size").and_then(Value::as_u64) == Some(0) => &empty,
        None => return Err(error(StatusCode::BAD_GATEWAY, "Historique Plex absent")),
    };
    if items.len() > 50
        || c.get("offset").is_some_and(|v| v.as_u64() != Some(offset))
        || c.get("size")
            .is_some_and(|v| v.as_u64() != Some(items.len() as u64))
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Pagination Plex non respectée",
        ));
    }
    let projected: Vec<Value> = items
        .iter()
        .map(|v| {
            json!({
                "genres":super::history_ids::genres(v),
                "historyId":super::history_ids::event_id(v),
                "mediaId":super::history_ids::media_id(v),
                "title":v.get("title").and_then(Value::as_str),
                "series":v.get("grandparentTitle").and_then(Value::as_str),
                "type":playback_type(v),
                "externalIds":super::history_ids::external_ids(v),
                "accountId":v.get("accountID").and_then(Value::as_u64),
                "seriesId":v.get("grandparentRatingKey").and_then(|id| id.as_u64().or_else(|| id.as_str()?.parse().ok())),
                "seasonNumber":v.get("parentIndex").and_then(Value::as_u64),
                "episodeNumber":v.get("index").and_then(Value::as_u64),
                "user":v.pointer("/User/title").and_then(Value::as_str),
                "posterId":history_poster_id(v),
                "album":music_identity(v).0,"artist":music_identity(v).1,
                "viewedAt":v.get("viewedAt").and_then(Value::as_u64)
            })
        })
        .collect();
    let total = c.get("totalSize").and_then(Value::as_u64);
    let next = if items.len() == 50 && total.is_none_or(|n| offset + 50 < n) {
        Some(offset + 50)
    } else {
        None
    };
    Ok(
        json!({"items":projected,"offset":offset,"total":total,"nextOffset":next,"source":"plex_history"}),
    )
}

/// Reads one history page using an already captured provider connection.
pub(crate) async fn personal_history_page(
    c: &Shared,
    settings: &RadarrSettings,
    offset: u64,
) -> Result<Value, ApiError> {
    if offset > 10_000_000 || !offset.is_multiple_of(50) {
        return Err(error(StatusCode::BAD_REQUEST, "Pagination Plex invalide"));
    }
    let path=format!("/status/sessions/history/all?sort=viewedAt%3Adesc&X-Plex-Container-Start={}&X-Plex-Container-Size=50&includeGuids=1",offset);
    history(&read(settings, &path, c.network_policy).await?, offset)
}
pub(crate) async fn playback_history(
    State(c): State<Shared>,
    Path(offset): Path<u64>,
) -> Result<Json<Value>, ApiError> {
    if offset > 10_000_000 || offset % 50 != 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Pagination Plex invalide"));
    }
    let s = c
        .plex
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Plex non configuré"))?;
    let path=format!("/status/sessions/history/all?sort=viewedAt%3Adesc&X-Plex-Container-Start={}&X-Plex-Container-Size=50&includeGuids=1",offset);
    let mut page = history(&read(&s, &path, c.network_policy).await?, offset)?;
    super::history_art::enrich_accounts(&s, c.network_policy, &mut page).await;
    super::history_art::enrich_audio_history(&s, c.network_policy, &mut page).await;
    Ok(Json(page))
}
pub(crate) async fn overview(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = c.plex.read().await.clone();
    let Some(s) = settings else {
        return Ok(Json(json!({"configured":false})));
    };
    let server = probe(&s, c.network_policy).await?;
    let sections = libraries(&read(&s, "/library/sections", c.network_policy).await?)?;
    Ok(Json(
        json!({"configured":true,"server":server,"libraries":sections}),
    ))
}
pub(crate) async fn recently_added(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = c
        .plex
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Plex non configuré"))?;
    let data = read(
        &settings,
        "/library/recentlyAdded?X-Plex-Container-Start=0&X-Plex-Container-Size=50&includeGuids=1",
        c.network_policy,
    )
    .await?;
    Ok(Json(inventory(&data, 0)?))
}

#[cfg(test)]
#[path = "catalog_metadata_tests.rs"]
mod notification_metadata_tests;

/// Music tracks use their album cover, episodes use their series poster.
pub(super) fn history_poster_id(item: &Value) -> Option<u64> {
    let keys = match item["type"].as_str() {
        Some("track") => ["parentRatingKey", "ratingKey", "grandparentRatingKey"],
        Some("episode") => ["grandparentRatingKey", "ratingKey", "parentRatingKey"],
        _ => ["ratingKey", "parentRatingKey", "grandparentRatingKey"],
    };
    keys.iter().find_map(|key| {
        item.get(*key)
            .and_then(|id| id.as_u64().or_else(|| id.as_str()?.parse().ok()))
            .filter(|id| *id > 0)
    })
}

#[cfg(test)]
#[test]
fn history_artwork_prefers_album_and_series_ids() {
    let track =
        json!({"type":"track","ratingKey":"1","parentRatingKey":"2","grandparentRatingKey":"3"});
    assert_eq!(history_poster_id(&track), Some(2));
    let episode =
        json!({"type":"episode","ratingKey":"1","parentRatingKey":"2","grandparentRatingKey":"3"});
    assert_eq!(history_poster_id(&episode), Some(3));
    assert_eq!(
        history_poster_id(&json!({"type":"track","parentRatingKey":0,"ratingKey":1})),
        Some(1)
    );
}

#[cfg(test)]
#[test]
fn inventory_season_title_preserves_series_identity() {
    assert_eq!(
        inventory_title(&json!({"type":"season","title":"Saison 1","parentTitle":"Vision"})),
        "Vision — Saison 1"
    );
    assert_eq!(
        inventory_title(&json!({"type":"season","title":"Saison 1"})),
        "Saison 1"
    );
    assert_eq!(
        inventory_title(&json!({"type":"movie","title":"Film","parentTitle":"Saga"})),
        "Film"
    );
}
