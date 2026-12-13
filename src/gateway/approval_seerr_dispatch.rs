use super::*;

/// Explicit session-protected dispatch; never exposed through the assistant Gateway.
pub(crate) async fn execute_seerr(
    State(c): State<Shared>,
    Path(id): Path<String>,
    Json(intent): Json<crate::seerr::RequestIntent>,
) -> Result<Json<Value>, ApiError> {
    crate::seerr::require_confirmation(&intent)?;
    let _guard = c.gateway.approval_lock.lock().await;
    let now = crate::security::session::now();
    let mut records = load(&c, now).await?;
    let item = records
        .iter()
        .find(|item| item.id == id)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Proposition introuvable"))?;
    let target = item
        .execution_target(now)
        .filter(|_| item.input.kind == ProposalKind::SeerrRequest)
        .ok_or_else(|| error(StatusCode::CONFLICT, "Exécution non autorisée"))?;
    let kind = if target.media_type == "series" {
        "tv"
    } else {
        "movie"
    };
    if !intent.matches_target(kind, target.external_id) {
        return Err(error(StatusCode::CONFLICT, "Identité Seerr incohérente"));
    }
    let settings = c.gateway.settings.read().await;
    if !origin_can_execute(&settings, &item.origin) {
        return Err(error(StatusCode::FORBIDDEN, "Origine Gateway inactive"));
    }
    if prior_execution_exists(&records, &id, target) {
        return Err(error(
            StatusCode::CONFLICT,
            "Une tentative existe déjà pour ce média : vérifiez Seerr",
        ));
    }
    let item = records
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or_else(storage_error)?;
    item.execution_attempted_at = Some(now);
    file(&c).save(&records).await.map_err(|_| storage_error())?;
    // Keep the approval lock and origin read guard until dispatch completes.
    // A failed or interrupted dispatch remains unknown and cannot be replayed.
    let (_, Json(result)) = crate::seerr::create_request(State(c.clone()), Json(intent)).await?;
    let request_id = result["requestId"]
        .as_u64()
        .filter(|id| *id > 0)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Résultat Seerr incertain"))?;
    let item = records
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or_else(storage_error)?;
    item.execution_request_id = Some(request_id);
    let response = json!({"proposal": item, "execution": execution_state(item)});
    file(&c).save(&records).await.map_err(|_| storage_error())?;
    drop(settings);
    Ok(Json(response))
}
