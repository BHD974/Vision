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
    let records = load(&c, now).await?;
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
    if !intent.matches_target(kind, target.external_id, item.input.seasons.as_deref()) {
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
    let original = item.clone();
    drop(settings);
    drop(_guard);
    // Revalidate after the serialized provider checks, immediately before dispatch.
    let reserve = async {
        let _guard = c.gateway.approval_lock.lock().await;
        let settings = c.gateway.settings.read().await;
        let mut records = load(&c, crate::security::session::now()).await?;
        if !origin_can_execute(&settings, &original.origin)
            || !records.iter().any(|item| item == &original)
        {
            return Err(error(StatusCode::CONFLICT, "Exécution non autorisée"));
        }
        reserve_attempt(&c, &mut records, &id).await
    };
    // Only a failed or interrupted dispatch after reservation remains unknown.
    let (_, Json(result), now) = crate::seerr::create_inner(&c, intent, None, reserve).await?;
    let request_id = result["requestId"]
        .as_u64()
        .filter(|id| *id > 0)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Résultat Seerr incertain"))?;
    record_receipt(&c, &id, now, request_id).await
}

#[cfg(test)]
#[path = "approval_seerr_flow_tests.rs"]
mod flow_tests;
