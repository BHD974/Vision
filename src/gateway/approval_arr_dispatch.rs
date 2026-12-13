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
    let mut records = load(&c, now).await?;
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
    let service_settings = match kind {
        ProposalKind::FilmAdd => c.settings.read().await.clone(),
        ProposalKind::SeriesAdd => c.sonarr.read().await.clone(),
        _ => None,
    }
    .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "ARR non configuré"))?;
    let client = ArrClient::new(&service_settings, c.network_policy).await?;
    let choice = ArrDraftChoice {
        root_folder_id: intent.root_folder_id,
        quality_profile_id: intent.quality_profile_id,
    };
    let (candidate, root, profile) = checked_choice(&client, item, target, &choice).await?;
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
    let item = records
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or_else(storage_error)?;
    let now = crate::security::session::now();
    if arr_review_target(item, now).is_none() {
        return Err(error(StatusCode::CONFLICT, "Approbation expirée"));
    }
    item.execution_attempted_at = Some(now);
    file(&c).save(&records).await.map_err(|_| storage_error())?;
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
    let item = records
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or_else(storage_error)?;
    item.execution_request_id = Some(
        result["id"]
            .as_u64()
            .filter(|id| *id > 0)
            .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Résultat ARR incertain"))?,
    );
    let response = json!({"proposal":item,"execution":execution_state(item)});
    file(&c).save(&records).await.map_err(|_| storage_error())?;
    drop(settings);
    Ok(Json(response))
}
