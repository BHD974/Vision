use super::*;
use crate::arr_client::{ArrClient, ReadErrors};

// Read-only Sonarr series catalog; never expose local paths or API credentials.
pub(crate) async fn sonarr_roots(c: &Shared, settings: &RadarrSettings) -> Option<Vec<String>> {
    let client = ArrClient::new(settings, c.network_policy).await.ok()?;
    let entries: Vec<Value> = client
        .get_json(
            "/api/v3/rootfolder",
            ReadErrors {
                transport: "Sonarr inaccessible",
                status: "Sonarr a refusé la requête",
                json: "Réponse Sonarr invalide",
            },
        )
        .await
        .ok()?;
    entries
        .iter()
        .map(|r| {
            r.get("path")
                .and_then(Value::as_str)
                .filter(|p| !p.trim().is_empty())
                .map(str::to_owned)
        })
        .collect()
}
/// Returns the full series catalog for the administrator view.
pub(crate) async fn sonarr_series(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    catalog(c, true).await
}

/// Reads series search fields without requesting filesystem roots.
pub(crate) async fn search_catalog(c: Shared) -> Result<Json<Value>, ApiError> {
    catalog(c, false).await
}

fn search_fields(row: &Value) -> Value {
    let aliases = crate::arr_client::alternate_titles(row);
    json!({
        "id":row["id"],"tvdbId":row["tvdbId"],"imdbId":row["imdbId"],"tmdbId":row["tmdbId"],
        "title":row["title"],"originalTitle":row["originalTitle"].as_str(),
        "alternateTitles":aliases,"sortTitle":row["sortTitle"],"year":row["year"],
        "genres":row["genres"],"status":row["status"],
        "monitored":row["monitored"].as_bool(),
        "qualityProfileId":row["qualityProfileId"].as_u64().filter(|id| *id > 0),
        "seriesType":row["seriesType"].as_str().filter(|value|
            matches!(*value, "standard" | "daily" | "anime")),
        "seasonCount":row["seasons"].as_array().map(Vec::len)
    })
}

fn series_poster(row: &Value) -> Option<&str> {
    row["images"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|image| image["coverType"] == "poster")
        .filter_map(|image| image["remoteUrl"].as_str())
        .find(|url| {
            url.starts_with("https://artworks.thetvdb.com/")
                || url.starts_with("https://image.tmdb.org/t/p/")
        })
}

async fn catalog(c: Shared, include_roots: bool) -> Result<Json<Value>, ApiError> {
    let settings = c
        .sonarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Sonarr non configuré"))?;
    let client = ArrClient::new(&settings, c.network_policy).await?;
    let series: Value = client
        .get_json(
            "/api/v3/series",
            ReadErrors {
                transport: "Sonarr inaccessible",
                status: "Sonarr a refusé la requête",
                json: "Réponse Sonarr invalide",
            },
        )
        .await?;
    let entries = series
        .as_array()
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Format Sonarr inattendu"))?;
    if !include_roots {
        let series: Vec<_> = entries.iter().map(search_fields).collect();
        return Ok(Json(json!({"series":series})));
    }
    let roots = sonarr_roots(&c, &settings).await;
    let mut items = Vec::with_capacity(entries.len());
    for r in entries {
        let poster = series_poster(r);
        let mut item = search_fields(r);
        for key in ["originalLanguage", "overview", "runtime", "network"] {
            item[key] = r[key].clone();
        }
        let root = resolve_movie_root(r, roots.as_deref().unwrap_or(&[]));
        item["rootFolderPath"] = json!(root);
        item["poster"] = json!(poster);
        let seasons = r["seasons"].as_array().map(|rows| {
            rows.iter()
                .map(|season| {
                    json!({"seasonNumber":season["seasonNumber"],"monitored":season["monitored"],
                        "statistics":season["statistics"]})
                })
                .collect::<Vec<_>>()
        });
        item["seasons"] = json!(seasons);
        items.push(item);
    }
    Ok(Json(
        json!({"source":"sonarr","count":items.len(),"series":items,"rootsAvailable":roots.is_some(),"roots":roots,"readOnly":true}),
    ))
}
// Read-only episode list scoped to an existing Sonarr series.
pub(crate) async fn sonarr_episodes(
    Path(series_id): Path<u64>,
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    if series_id == 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Série invalide"));
    }
    let settings = c
        .sonarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Sonarr non configuré"))?;
    let client = ArrClient::new(&settings, c.network_policy).await?;
    let series: Value = client
        .get_json_with_status(
            &format!("/api/v3/series/{series_id}"),
            ReadErrors {
                transport: "Sonarr inaccessible",
                status: "Série introuvable dans Sonarr",
                json: "Réponse série Sonarr invalide",
            },
            StatusCode::NOT_FOUND,
        )
        .await?;
    if series.get("id").and_then(Value::as_u64) != Some(series_id) {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Identifiant de série incohérent",
        ));
    }
    let value: Value = client
        .get_json_with_query(
            "/api/v3/episode",
            &[("seriesId", series_id)],
            ReadErrors {
                transport: "Épisodes Sonarr inaccessibles",
                status: "Sonarr a refusé les épisodes",
                json: "Réponse épisodes Sonarr invalide",
            },
        )
        .await?;
    let entries = value
        .as_array()
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Format épisodes Sonarr inattendu"))?;
    let episodes:Vec<Value>=entries.iter().filter(|e|e.get("seriesId").and_then(Value::as_u64)==Some(series_id))
        .map(|e|json!({
            "id":e.get("id"),"seriesId":series_id,"seasonNumber":e.get("seasonNumber"),
            "episodeNumber":e.get("episodeNumber"),"title":e.get("title"),
            "airDateUtc":e.get("airDateUtc"),"hasFile":e.get("hasFile"),"episodeFileId":e.get("episodeFileId"),
            "monitored":e.get("monitored"),"overview":e.get("overview"),
            "absoluteEpisodeNumber":e.get("absoluteEpisodeNumber"),"sceneSeasonNumber":e.get("sceneSeasonNumber"),
            "sceneEpisodeNumber":e.get("sceneEpisodeNumber"),"sceneAbsoluteEpisodeNumber":e.get("sceneAbsoluteEpisodeNumber")
        })).collect();
    let season_inventory = series["seasons"].as_array().map(|seasons| {
        seasons
            .iter()
            .map(|row| {
                json!({"seasonNumber":row["seasonNumber"],
                    "totalEpisodeCount":row.pointer("/statistics/totalEpisodeCount")})
            })
            .collect::<Vec<_>>()
    });
    // One inventory request per series, not per episode. Shared files retain their ID.
    let files_result = async {
        let value: Value = client
            .get_json_with_query(
                "/api/v3/episodefile",
                &[("seriesId", series_id)],
                ReadErrors {
                    transport: "Épisodes Sonarr inaccessibles",
                    status: "Sonarr a refusé les épisodes",
                    json: "Réponse épisodes Sonarr invalide",
                },
            )
            .await
            .ok()?;
        let entries = value.as_array()?;
        let mut seen = std::collections::HashSet::new();
        let mut files = Vec::new();
        for f in entries {
            let id = f.get("id").and_then(Value::as_u64)?;
            if id == 0
                || f.get("seriesId").and_then(Value::as_u64) != Some(series_id)
                || !seen.insert(id)
            {
                return None;
            }
            files.push(json!({
                "id":id,"seriesId":series_id,"size":f.get("size"),
                "quality":f.pointer("/quality/quality/name"),
                "languages":f.get("languages"),
                "mediaInfo":f.get("mediaInfo")
            }));
        }
        Some(files)
    }
    .await;
    let roots = sonarr_roots(&c, &settings).await;
    let root = resolve_movie_root(&series, roots.as_deref().unwrap_or(&[]));
    let storage_files = files_result.as_ref().map(|files| {
        files
            .iter()
            .map(|file| {
                let mut item = file.clone();
                item["rootFolderPath"] = json!(series.get("path").and_then(Value::as_str));
                item
            })
            .collect::<Vec<_>>()
    });
    let storage = storage_files
        .as_deref()
        .map(crate::radarr_catalog::storage_domain::sonarr_inventory);
    Ok(Json(
        json!({"storage":storage,"source":"sonarr","seriesId":series_id,"title":series.get("title"),"seriesSummary":search_fields(&series),
            "seasonInventory":season_inventory,"inventoryScoped":episodes.len()==entries.len(),
            "rootFolderPath":root,"count":episodes.len(),"episodes":episodes,"episodeFilesAvailable":files_result.is_some(),"episodeFiles":files_result,"readOnly":true}),
    ))
}

// Concurrent readers share a short-lived result rather than starting duplicate scans.
pub(crate) struct StorageSnapshot {
    pub(crate) settings: RadarrSettings,
    pub(crate) finished: tokio::time::Instant,
    pub(crate) payload: Value,
}

pub(crate) async fn sonarr_storage(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let mut guard = c.sonarr_storage_scan.lock().await;
    let settings = c
        .sonarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Sonarr non configuré"))?;
    if let Some(snapshot) = guard.as_ref() {
        if snapshot.settings.url == settings.url
            && snapshot.settings.api_key == settings.api_key
            && snapshot.finished.elapsed() < std::time::Duration::from_secs(30)
        {
            return Ok(Json(snapshot.payload.clone()));
        }
    }
    *guard = None;
    let client = ArrClient::new(&settings, c.network_policy).await?;
    let series: Vec<Value> = client
        .get_json(
            "/api/v3/series",
            ReadErrors {
                transport: "Sonarr inaccessible",
                status: "Sonarr a refusé la requête",
                json: "Réponse séries Sonarr invalide",
            },
        )
        .await?;
    let roots = sonarr_roots(&c, &settings).await;
    let series: Vec<Value> = series
        .into_iter()
        .map(|item| {
            json!({
                "id": item.get("id"),
                "rootFolderPath": resolve_movie_root(&item, roots.as_deref().unwrap_or(&[]))
            })
        })
        .collect();
    let mut doctor = crate::radarr_catalog::storage_domain::media_doctor::SonarrDiagnostics::new();
    let mut inventory = crate::radarr_catalog::storage_domain::SonarrAccumulator::new(
        &series,
        roots.as_deref().unwrap_or(&[]),
    );
    let total = series.len();
    doctor.set_series_total(total);
    let mut scanned = 0;
    let mut seen = std::collections::HashSet::new();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(120);
    for item in series.iter().take(5000) {
        let Some(id) = item.get("id").and_then(Value::as_u64).filter(|id| *id > 0) else {
            inventory.mark_incomplete();
            continue;
        };
        if !seen.insert(id) {
            inventory.mark_incomplete();
            continue;
        }
        let query = [("seriesId", id)];
        let request = client.get_json_with_query::<Vec<Value>>(
            "/api/v3/episodefile",
            &query,
            ReadErrors {
                transport: "Fichiers Sonarr inaccessibles",
                status: "Sonarr a refusé les fichiers",
                json: "Réponse fichiers Sonarr invalide",
            },
        );
        match tokio::time::timeout_at(deadline, request).await {
            Ok(Ok(files)) => {
                for file in &files {
                    doctor.inspect(file, id);
                    if file.get("seriesId").and_then(Value::as_u64) == Some(id) {
                        inventory.add(file);
                    } else {
                        inventory.mark_incomplete();
                    }
                }
                scanned += 1;
                doctor.scanned_series();
            }
            Ok(Err(_)) => {
                inventory.mark_incomplete();
                doctor.skip_series();
            }
            Err(_) => break,
        }
    }
    if scanned != total {
        inventory.mark_incomplete();
        doctor.skip_series();
    }
    let diagnostics = doctor.finish();
    let storage = inventory.finish();
    let payload = json!({
        "source":"sonarr",
        "complete":storage.complete_bytes.is_some(),
        "storage":storage,
        "diagnostics":diagnostics,
        "readOnly":true,
        "seriesScanned":scanned,
        "seriesTotal":total
    });
    let current = c.sonarr.read().await;
    if !current
        .as_ref()
        .is_some_and(|value| value.url == settings.url && value.api_key == settings.api_key)
    {
        return Err(error(
            StatusCode::CONFLICT,
            "Configuration Sonarr modifiée pendant l'analyse",
        ));
    }
    *guard = Some(StorageSnapshot {
        settings,
        finished: tokio::time::Instant::now(),
        payload: payload.clone(),
    });
    Ok(Json(payload))
}

#[cfg(test)]
#[test]
fn series_search_preserves_alias_forms_without_catalog_paths() {
    let series = search_fields(&json!({
        "title":"Example","originalTitle":"Original","rootFolderPath":"private",
        "alternateTitles":[" First ",{"title":"Second","path":"private"},null,"","bad\nname"],
        "seasons":[{"statistics":{"private":true}}]
    }));
    assert_eq!(series["originalTitle"], "Original");
    assert_eq!(series["alternateTitles"], json!(["First", "Second"]));
    assert_eq!(series["seasonCount"], 1);
    assert!(!series.to_string().contains("private"));
}

#[cfg(test)]
#[test]
fn series_poster_skips_unusable_entries_without_relaxing_the_allowlist() {
    let valid = "https://artworks.thetvdb.com/banners/example.jpg";
    let mut row = json!({"images":[
        {"coverType":"fanart","remoteUrl":"https://image.tmdb.org/t/p/w500/fan.jpg"},
        {"coverType":"poster","remoteUrl":null},
        {"coverType":"poster","remoteUrl":"https://example.invalid/private"},
        {"coverType":"poster","remoteUrl":valid},
        {"coverType":"poster","remoteUrl":"https://image.tmdb.org/t/p/w500/other.jpg"}
    ]});
    assert_eq!(series_poster(&row), Some(valid));
    row["images"].as_array_mut().unwrap().truncate(3);
    assert_eq!(series_poster(&row), None);
}
