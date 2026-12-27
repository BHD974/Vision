use super::*;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ArrExecution {
    root_folder_id: u64,
    quality_profile_id: u64,
    external_id: u64,
    verified_title: String,
    root_name: String,
    profile_name: String,
    confirmed: bool,
}

pub(crate) async fn execute_arr(
    State(c): State<Shared>,
    Path(id): Path<String>,
    Json(intent): Json<ArrExecution>,
) -> Result<Json<Value>, ApiError> {
    if !intent.confirmed {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Confirmation humaine requise",
        ));
    }
    let _guard = c.gateway.approval_lock.lock().await;
    let now = crate::security::session::now();
    let records = load(&c, now).await?;
    let item = records
        .iter()
        .find(|item| item.id == id)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Proposition introuvable"))?;
    let settings = c.gateway.settings.read().await;
    let target = arr_review_target(item, now)
        .filter(|_| origin_can_execute(&settings, &item.origin))
        .ok_or_else(|| error(StatusCode::CONFLICT, "Proposition ARR non éligible"))?;
    if target.external_id != intent.external_id || prior_execution_exists(&records, &id, target) {
        return Err(error(
            StatusCode::CONFLICT,
            "Identité ou tentative ARR incohérente",
        ));
    }
    let kind = item.input.kind;
    let store = if kind == ProposalKind::FilmAdd {
        &c.settings
    } else {
        &c.sonarr
    };
    let service_settings = store
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "ARR non configuré"))?;
    drop(settings);
    drop(_guard);
    let client = ArrClient::new(&service_settings, c.network_policy).await?;
    let choice = ArrDraftChoice {
        root_folder_id: intent.root_folder_id,
        quality_profile_id: intent.quality_profile_id,
    };
    let (candidate, root, profile) = checked_choice(&client, kind, target, &choice).await?;
    if candidate["title"].as_str() != Some(intent.verified_title.as_str())
        || root != intent.root_name
        || profile != intent.profile_name
    {
        return Err(error(
            StatusCode::CONFLICT,
            "Titre ou destination ARR modifiés",
        ));
    }
    let target = target.clone();
    let (path, field, add_options) = if kind == ProposalKind::FilmAdd {
        ("/api/v3/movie", "tmdbId", json!({"searchForMovie":false}))
    } else {
        (
            "/api/v3/series",
            "tvdbId",
            json!({"monitor":"all","searchForMissingEpisodes":false,"searchForCutoffUnmetEpisodes":false}),
        )
    };
    let mut payload = json!({
        "title":candidate["title"],
        "rootFolderPath":root,
        "qualityProfileId":choice.quality_profile_id,
        "monitored":true,
        "addOptions":add_options
    });
    payload[field] = json!(target.external_id);
    if kind == ProposalKind::FilmAdd {
        payload["minimumAvailability"] = json!("released");
    } else {
        payload["seasonFolder"] = json!(true);
        payload["seriesType"] = candidate["seriesType"].clone();
        if payload["seriesType"].is_null() {
            payload["seriesType"] = json!("standard");
        }
        if let Some(seasons) = candidate["seasons"].as_array() {
            payload["seasons"] = json!(seasons);
        }
    }
    let _guard = c.gateway.approval_lock.lock().await;
    let mut records = load(&c, crate::security::session::now()).await?;
    let settings = c.gateway.settings.read().await;
    ensure_current(&records, &settings, item, &target)?;
    let current = store.read().await;
    if current.as_ref().is_none_or(|value| {
        value.url != service_settings.url || value.api_key != service_settings.api_key
    }) {
        return Err(error(StatusCode::CONFLICT, "Configuration ARR modifiée"));
    }
    let now = reserve_attempt(&c, &mut records, &id).await?;
    drop(current);
    drop(settings);
    drop(_guard);
    let response = client
        .post(path)
        .json(&payload)
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Résultat ARR incertain"))?;
    if !response.status().is_success() {
        return Err(error(StatusCode::BAD_GATEWAY, "Résultat ARR incertain"));
    }
    let result: Value = ArrClient::parse_json_response(response, ERRORS).await?;
    if !matches_identity(kind, &target, &result) {
        return Err(error(StatusCode::BAD_GATEWAY, "Résultat ARR incertain"));
    }
    let request_id = result["id"]
        .as_u64()
        .filter(|id| *id > 0)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Résultat ARR incertain"))?;
    record_receipt(&c, &id, now, request_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[tokio::test]
    async fn configuration_change_during_lookup_blocks_reservation_and_post() {
        let dir = std::env::temp_dir().join(format!("arr-drift-{}", OsRng.next_u64()));
        std::fs::create_dir(&dir).unwrap();
        let c = crate::router_tests::test_state(&dir);
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let changed = c.clone();
        let app = Router::new()
            .route(
                "/api/v3/movie",
                get(|| async { Json(json!([])) }).post(move || {
                    let counter = counter.clone();
                    async move {
                        counter.fetch_add(1, Ordering::SeqCst);
                        Json(json!({"id":7,"tmdbId":42}))
                    }
                }),
            )
            .route(
                "/api/v3/rootfolder",
                get(|| async { Json(json!([{"id":1,"path":"/movies"}])) }),
            )
            .route(
                "/api/v3/qualityprofile",
                get(|| async { Json(json!([{"id":2,"name":"HD"}])) }),
            )
            .route(
                "/api/v3/movie/lookup",
                get(move || {
                    let changed = changed.clone();
                    async move {
                        changed.settings.write().await.as_mut().unwrap().api_key = "rotated".into();
                        Json(json!([{"id":0,"tmdbId":42,"title":"Demo"}]))
                    }
                }),
            );
        let (url, server) = crate::router_tests::test_server(app).await;
        *c.settings.write().await = Some(crate::models::RadarrSettings {
            url,
            api_key: "test".into(),
        });
        *c.gateway.settings.write().await = origin_tests::settings(true, false, vec!["propose"]);
        let input = json!({"kind":"film_add","title":"Demo","justification":"Review",
            "consequences":"Add only",
            "target":{"mediaType":"movie","source":"tmdb","externalId":42}});
        let origin = Extension(GrantedOrigin("key-1".into()));
        let Json(saved) = propose(
            State(c.clone()),
            origin,
            Json(serde_json::from_value(input).unwrap()),
        )
        .await
        .unwrap();
        let id = saved["proposal"]["id"].as_str().unwrap().to_owned();
        let _ = decide(
            State(c.clone()),
            Path(id.clone()),
            Json(Decision {
                status: ProposalStatus::Approved,
            }),
        )
        .await
        .unwrap();
        let intent = ArrExecution {
            root_folder_id: 1,
            quality_profile_id: 2,
            external_id: 42,
            verified_title: "Demo".into(),
            root_name: "/movies".into(),
            profile_name: "HD".into(),
            confirmed: true,
        };
        let result = execute_arr(State(c.clone()), Path(id.clone()), Json(intent)).await;
        assert_eq!(result.unwrap_err().0, StatusCode::CONFLICT);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let state = status_for_origin(&c, "key-1", &id).await.unwrap();
        assert_eq!(state["execution"]["state"], "not_executed");
        server.abort();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
