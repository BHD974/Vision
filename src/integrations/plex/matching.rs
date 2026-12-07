use super::*;

pub(super) fn external_match(item: &Value, candidates: &[Value]) -> Value {
    let ids = item["externalIds"].as_array();
    let mut matches = std::collections::BTreeSet::new();
    let mut conflict = false;
    for candidate in candidates {
        let Some(id) = candidate["id"].as_u64() else {
            continue;
        };
        let mut equal = false;
        let mut different = false;
        for (prefix, field) in [
            ("tmdb://", "tmdbId"),
            ("tvdb://", "tvdbId"),
            ("imdb://", "imdbId"),
        ] {
            let value = candidate.get(field).and_then(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .or_else(|| v.as_u64().filter(|n| *n > 0).map(|n| n.to_string()))
            });
            let Some(value) = value.filter(|v| !v.is_empty() && v != "0") else {
                continue;
            };
            for external in ids
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(|v| v.strip_prefix(prefix))
            {
                if external == value {
                    equal = true;
                } else {
                    different = true;
                }
            }
        }
        if equal {
            matches.insert(id);
            conflict |= different;
        }
    }
    if conflict || matches.len() > 1 {
        json!({"status":"ambiguous"})
    } else if let Some(id) = matches.iter().next() {
        json!({"status":"matched","id":id})
    } else {
        json!({"status":"unmatched"})
    }
}

/// A Plex catalogue match proves media identity, not shared physical file identity.
fn storage_association(association: &Value, plex_item: &Value, sources: &[Value]) -> Value {
    if association["status"] != "matched" {
        return json!({"status":"unverified","reason":"Association non confirmée"});
    }
    let Some(id) = association["id"].as_u64() else {
        return json!({"status":"unverified","reason":"Identifiant absent"});
    };
    let mut matches = sources.iter().filter(|v| v["id"].as_u64() == Some(id));
    let (Some(source), None) = (matches.next(), matches.next()) else {
        return json!({"status":"unverified","reason":"Source absente ou ambiguë"});
    };
    let declared = source["size"].as_u64();
    let parts = plex_item["media"]
        .as_array()
        .filter(|v| v.len() == 1)
        .and_then(|v| v.first())
        .and_then(|v| v["parts"].as_array())
        .filter(|v| v.len() == 1)
        .and_then(|v| v.first())
        .and_then(|v| v["size"].as_u64());
    match (declared, parts) {
        (Some(radarr_bytes), Some(plex_bytes))
            if radarr_bytes > 0 && radarr_bytes == plex_bytes =>
        {
            json!({"status":"size_consistent","sourceBytes":radarr_bytes,"plexBytes":plex_bytes,
                "sharedPhysicalFile":false,"includeInCombinedTotal":false})
        }
        (Some(radarr_bytes), Some(plex_bytes)) => {
            json!({"status":"size_mismatch","sourceBytes":radarr_bytes,"plexBytes":plex_bytes,
                "sharedPhysicalFile":false,"includeInCombinedTotal":false})
        }
        _ => json!({"status":"unverified","reason":"Taille ou version unique indisponible",
            "sharedPhysicalFile":false,"includeInCombinedTotal":false}),
    }
}

pub(crate) struct CandidateCache {
    key: [u8; 32],
    loaded: std::time::Instant,
    items: Vec<Value>,
}
async fn cached_candidates(c: Shared, series: bool) -> Option<Vec<Value>> {
    let settings = if series {
        c.sonarr.read().await.clone()
    } else {
        c.settings.read().await.clone()
    }?;
    use sha2::Digest;
    let key: [u8; 32] = sha2::Sha256::digest(serde_json::to_vec(&settings).ok()?).into();
    let cached = {
        let cache = if series {
            c.series_candidate_cache.lock().await
        } else {
            c.movie_candidate_cache.lock().await
        };
        cache
            .as_ref()
            .filter(|v| v.key == key && v.loaded.elapsed() < std::time::Duration::from_secs(60))
            .map(|entry| entry.items.clone())
    };
    if let Some(items) = cached {
        return Some(items);
    }
    let Json(data) = if series {
        sonarr_series(State(c.clone())).await.ok()?
    } else {
        radarr_movies(State(c.clone())).await.ok()?
    };
    let current = if series {
        c.sonarr.read().await.clone()
    } else {
        c.settings.read().await.clone()
    }?;
    let current_key: [u8; 32] = sha2::Sha256::digest(serde_json::to_vec(&current).ok()?).into();
    if key != current_key {
        return None;
    }
    let items:Vec<Value>=data[if series {"series"} else {"movies"}].as_array()?.iter().map(|v|json!({
        "id":v.get("id"),"tmdbId":v.get("tmdbId"),"tvdbId":v.get("tvdbId"),"imdbId":v.get("imdbId")
    })).collect();
    if items.len() <= 100_000 {
        let mut cache = if series {
            c.series_candidate_cache.lock().await
        } else {
            c.movie_candidate_cache.lock().await
        };
        *cache = Some(CandidateCache {
            key,
            loaded: std::time::Instant::now(),
            items: items.clone(),
        });
    }
    Some(items)
}

pub(crate) async fn match_inventory(
    State(c): State<Shared>,
    Path((section, offset)): Path<(u64, u64)>,
) -> Result<Json<Value>, ApiError> {
    let Json(mut page) = library_inventory(State(c.clone()), Path((section, offset))).await?;
    let items = page["items"]
        .as_array_mut()
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Inventaire Plex invalide"))?;
    let movies = if items.iter().any(|v| v["type"] == "movie") {
        cached_candidates(c.clone(), false).await
    } else {
        None
    };
    let series = if items.iter().any(|v| v["type"] == "show") {
        cached_candidates(c.clone(), true).await
    } else {
        None
    };
    let detail_movies = if movies.is_some() {
        radarr_movies(State(c.clone()))
            .await
            .ok()
            .and_then(|Json(v)| v["movies"].as_array().cloned())
    } else {
        None
    };
    for item in items {
        let (source, candidates) = match item["type"].as_str() {
            Some("movie") => ("radarr", movies.as_ref()),
            Some("show") => ("sonarr", series.as_ref()),
            _ => {
                item["association"] = json!({"status":"unsupported"});
                continue;
            }
        };
        let mut association = candidates
            .map(|v| external_match(item, v))
            .unwrap_or_else(|| json!({"status":"unavailable"}));
        association["source"] = json!(source);
        if source == "radarr" {
            item["storageAssociation"] = detail_movies
                .as_deref()
                .map(|sources| storage_association(&association, item, sources))
                .unwrap_or_else(
                    || json!({"status":"unverified","reason":"Inventaire Radarr indisponible"}),
                );
        } else {
            item["storageAssociation"] =
                json!({"status":"unverified","reason":"Fichier Sonarr non identifié"});
        }
        item["association"] = association;
    }
    Ok(Json(page))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Router};
    use tokio::sync::Notify;

    #[test]
    fn plex_storage_match_never_proves_shared_physical_path() {
        let plex = json!({"media":[{"parts":[{"size":400}]}]});
        let source = [json!({"id":7,"size":400})];
        let matched = json!({"status":"matched","id":7});
        let result = storage_association(&matched, &plex, &source);
        assert_eq!(result["status"], "size_consistent");
        assert_eq!(result["sharedPhysicalFile"], false);
        assert_eq!(result["includeInCombinedTotal"], false);
        assert_eq!(
            storage_association(
                &matched,
                &json!({"media":[{"parts":[{"size":300}]}]}),
                &source
            )["status"],
            "size_mismatch"
        );
        assert_eq!(
            storage_association(
                &matched,
                &json!({"media":[{"parts":[{"size":400}]},{"parts":[{"size":400}]}]}),
                &source
            )["status"],
            "unverified"
        );
        assert_eq!(
            storage_association(&json!({"status":"ambiguous"}), &plex, &source)["status"],
            "unverified"
        );
    }

    #[tokio::test]
    async fn candidate_cache_does_not_hold_mutex_during_upstream_read() {
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let mock = Router::new().route(
            "/api/v3/movie",
            get({
                let entered = entered.clone();
                let release = release.clone();
                move || {
                    let entered = entered.clone();
                    let release = release.clone();
                    async move {
                        entered.notify_one();
                        release.notified().await;
                        Json(json!([]))
                    }
                }
            }),
        );
        let (url, mock_task) = crate::router_tests::test_server(mock).await;
        let state = crate::router_tests::test_state(std::path::Path::new("/unused-test-config"));
        *state.settings.write().await = Some(RadarrSettings {
            url,
            api_key: "mock-key".into(),
        });
        let cache = state.clone();
        let operation = tokio::spawn(cached_candidates(state, false));
        tokio::time::timeout(Duration::from_secs(5), entered.notified())
            .await
            .unwrap();
        assert!(
            cache.movie_candidate_cache.try_lock().is_ok(),
            "cache lock held during upstream HTTP"
        );
        release.notify_one();
        assert!(operation.await.unwrap().is_some());
        mock_task.abort();
    }
}
