use super::*;

/// Persists the attempt while the caller holds the approval lock.
pub(super) async fn reserve_attempt(
    c: &Shared,
    records: &mut Vec<Proposal>,
    id: &str,
) -> Result<u64, ApiError> {
    let now = crate::security::session::now();
    let item = records
        .iter()
        .find(|item| item.id == id)
        .ok_or_else(storage_error)?;
    let target = match item.input.kind {
        ProposalKind::FilmAdd | ProposalKind::SeriesAdd => arr_review_target(item, now),
        ProposalKind::SeerrRequest => item.execution_target(now),
        ProposalKind::LidarrArtist
        | ProposalKind::QualityReview
        | ProposalKind::StorageReview
        | ProposalKind::PortainerRestart => None,
    };
    let target = target.ok_or_else(|| error(StatusCode::CONFLICT, "Approbation expirée"))?;
    if prior_execution_exists(records, id, target) {
        return Err(error(
            StatusCode::CONFLICT,
            "Tentative préalable pour cette cible",
        ));
    }
    let item = records
        .iter_mut()
        .find(|item| item.id == id)
        .filter(|item| item.execution_attempted_at.is_none())
        .filter(|item| item.execution_request_id.is_none())
        .ok_or_else(|| error(StatusCode::CONFLICT, "Tentative déjà enregistrée"))?;
    item.execution_attempted_at = Some(now);
    file(c).save(records).await.map_err(|_| storage_error())?;
    Ok(now)
}

/// Reserves an attested operation in the same durable inbox as human dispatches.
pub(in crate::gateway) async fn reserve_delegated(
    c: &Shared,
    origin: &crate::gateway::auth::GrantedOrigin,
    credential: &crate::gateway::auth::GrantedCredential,
    mut item: Proposal,
    expected: &crate::models::RadarrSettings,
) -> Result<u64, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let settings = c.gateway.settings.read().await;
    let scope = delegated_scope(item.input.kind)
        .ok_or_else(|| error(StatusCode::FORBIDDEN, "Opération non déléguée"))?;
    let store = match item.input.kind {
        ProposalKind::FilmAdd => &c.settings,
        ProposalKind::SeriesAdd => &c.sonarr,
        ProposalKind::LidarrArtist => &c.lidarr,
        ProposalKind::SeerrRequest => &c.seerr,
        _ => return Err(error(StatusCode::FORBIDDEN, "Opération non déléguée")),
    };
    let current = store.read().await;
    if current
        .as_ref()
        .is_none_or(|value| value.url != expected.url || value.api_key != expected.api_key)
    {
        return Err(error(
            StatusCode::CONFLICT,
            "Configuration du service modifiée",
        ));
    }
    let now = crate::security::session::now();
    if now >= item.expires_at
        || !settings.mcp_enabled
        || !credential.still_authorized(&settings, origin, "mcp")
        || !credential.still_authorized(&settings, origin, scope)
    {
        return Err(error(
            StatusCode::FORBIDDEN,
            "Confirmation expirée ou révoquée",
        ));
    }
    let mut records = load(c, now).await?;
    if item.origin != origin.0
        || item.created_at > now
        || item.execution_attempted_at.is_some()
        || item.execution_request_id.is_some()
        || item.release_attempt.is_some()
        || item.status != ProposalStatus::Attested
        || item.decided_at.is_some()
        || records.iter().any(|prior| prior.id == item.id)
        || !make_room(&mut records, MAX_RECORDS, now)
    {
        return Err(error(
            StatusCode::CONFLICT,
            "Réservation déléguée impossible",
        ));
    }
    let target = item.input.target.clone().ok_or_else(storage_error)?;
    let id = item.id.clone();
    item.execution_attempted_at = Some(now);
    records.push(item);
    if prior_execution_exists(&records, &id, &target) {
        return Err(error(
            StatusCode::CONFLICT,
            "Tentative préalable pour cette cible",
        ));
    }
    file(c).save(&records).await.map_err(|_| storage_error())?;
    drop(current);
    Ok(now)
}

fn delegated_scope(kind: ProposalKind) -> Option<&'static str> {
    match kind {
        ProposalKind::FilmAdd => Some("execute_radarr_add"),
        ProposalKind::SeriesAdd => Some("execute_sonarr_add"),
        ProposalKind::LidarrArtist => Some("execute_lidarr_add"),
        ProposalKind::SeerrRequest => Some("execute_seerr_request"),
        _ => None,
    }
}

/// Read-only access to the caller's attested attempt, without a propose grant.
pub(in crate::gateway) async fn delegated_status(
    c: &Shared,
    origin: &crate::gateway::auth::GrantedOrigin,
    credential: &crate::gateway::auth::GrantedCredential,
    id: &str,
) -> Result<Value, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let settings = c.gateway.settings.read().await;
    let unavailable = || error(StatusCode::NOT_FOUND, "Tentative déléguée indisponible");
    if !settings.mcp_enabled || !credential.still_authorized(&settings, origin, "mcp") {
        return Err(unavailable());
    }
    let now = crate::security::session::now();
    let records = load(c, now).await?;
    let item = records
        .iter()
        .find(|item| {
            item.id == id && item.origin == origin.0 && item.status == ProposalStatus::Attested
        })
        .ok_or_else(unavailable)?;
    let scope = if item.portainer_record.is_some() {
        portainer_review::delegated::scope(item).ok_or_else(unavailable)?
    } else if item.release_attempt.is_some() {
        "execute_arr_grab"
    } else {
        delegated_scope(item.input.kind).ok_or_else(unavailable)?
    };
    if !credential.still_authorized(&settings, origin, scope) {
        return Err(unavailable());
    }
    let reviews = observation::review::load_reviews(c).await?;
    let mut result = json!({"confirmation_id":id,"execution":execution_state(item),
        "nextStep":next_step(item, now),"human_approval_verified":false,
        "administratorReview":observation::review::project(item, &reviews)});
    drop(settings);
    drop(_guard);
    if item.portainer_record.is_some() {
        return portainer_review::delegated::status(c, origin, credential, item, result).await;
    }
    if item.release_attempt.is_some() {
        return release::delegated::status(c, origin, credential, item, result).await;
    }
    if let Some(readback) =
        crate::gateway::seerr_readback::read_saved(c, origin, credential, item).await
    {
        result["seerrReadback"] = readback;
    }
    Ok(result)
}

/// Merges a receipt into the current inbox without overwriting other decisions.
pub(in crate::gateway) async fn record_receipt(
    c: &Shared,
    id: &str,
    attempted_at: u64,
    request_id: u64,
) -> Result<Json<Value>, ApiError> {
    if request_id == 0 {
        return Err(error(StatusCode::CONFLICT, "Reçu d'exécution invalide"));
    }
    let _guard = c.gateway.approval_lock.lock().await;
    let mut records = load(c, crate::security::session::now()).await?;
    let item = records
        .iter_mut()
        .find(|item| item.id == id)
        .filter(|item| item.execution_attempted_at == Some(attempted_at))
        .filter(|item| item.execution_request_id.is_none())
        .filter(|item| item.release_attempt.is_none() && delegated_scope(item.input.kind).is_some())
        .ok_or_else(storage_error)?;
    item.execution_request_id = Some(request_id);
    let response = json!({"proposal":item,"execution":execution_state(item)});
    file(c).save(&records).await.map_err(|_| storage_error())?;
    Ok(Json(response))
}

// Validate all journal access, including release execution and administrative decisions.
pub(super) fn validate_attempt_records(records: &[Proposal]) -> Result<(), ApiError> {
    let mut ids = std::collections::HashSet::new();
    let mut fingerprints = std::collections::HashSet::new();
    if records.iter().any(|item| {
        let legacy_seerr = item.input.kind == ProposalKind::SeerrRequest
            && item.status == ProposalStatus::Approved
            && item.release_attempt.is_none();
        let attempted = item.execution_attempted_at.is_some();
        let has_receipt = item.execution_request_id.is_some();
        let has_release = item.release_attempt.is_some();
        !ids.insert(&item.id)
            || !portainer_review::valid_record(item)
            || item.execution_request_id == Some(0)
            || has_receipt && !attempted && !legacy_seerr
            || has_release
                && (!attempted
                    || has_receipt
                    || item.input.kind != ProposalKind::QualityReview
                    || release::validated_fingerprint(item)
                        .is_none_or(|fingerprint| !fingerprints.insert(fingerprint)))
            || (attempted || has_receipt)
                && !matches!(
                    item.status,
                    ProposalStatus::Approved | ProposalStatus::Attested
                )
            || item.status == ProposalStatus::Attested
                && (!attempted
                    || item.decided_at.is_some()
                    || (!has_release
                        && delegated_scope(item.input.kind).is_none()
                        && portainer_review::delegated::scope(item).is_none()))
    }) {
        return Err(storage_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_persisted_records_block_attempt_transitions() {
        let data = json!({
            "id":"test","origin":"test","createdAt":1,"expiresAt":100,
            "status":"approved","decidedAt":2,"executionAttemptedAt":3,
            "input":{"kind":"film_add","title":"Demo","justification":"Test",
                "consequences":"Add only",
                "target":{"mediaType":"movie","source":"tmdb","externalId":42}}
        });
        let item: Proposal = serde_json::from_value(data).unwrap();
        assert!(validate_attempt_records(std::slice::from_ref(&item)).is_ok());
        assert!(validate_attempt_records(&[item.clone(), item.clone()]).is_err());
        let mut invalid = item;
        invalid.execution_request_id = Some(0);
        assert!(validate_attempt_records(std::slice::from_ref(&invalid)).is_err());
        invalid.execution_request_id = Some(1);
        invalid.execution_attempted_at = None;
        assert!(validate_attempt_records(std::slice::from_ref(&invalid)).is_err());
        invalid.input.kind = ProposalKind::SeerrRequest;
        assert!(validate_attempt_records(std::slice::from_ref(&invalid)).is_ok());
        invalid.status = ProposalStatus::Attested;
        assert!(validate_attempt_records(std::slice::from_ref(&invalid)).is_err());
        invalid.status = ProposalStatus::Refused;
        invalid.execution_attempted_at = Some(3);
        assert!(validate_attempt_records(&[invalid]).is_err());
    }

    #[tokio::test]
    async fn ambiguous_journal_blocks_reads_and_decisions_without_overwriting() {
        let dir = std::env::temp_dir().join(format!("vision-journal-{}", OsRng.next_u64()));
        tokio::fs::create_dir(&dir).await.unwrap();
        let c = crate::router_tests::test_state(&dir);
        let data = json!({
            "id":"duplicate","origin":"test","createdAt":1,"expiresAt":100,
            "status":"pending","decidedAt":null,
            "input":{"kind":"quality_review","title":"Demo","justification":"Test",
                "consequences":"Review"}
        });
        let item: Proposal = serde_json::from_value(data).unwrap();
        let records = vec![item.clone(), item];
        file(&c).save(&records).await.unwrap();
        assert!(load(&c, 2).await.is_err());
        assert!(list(State(c.clone())).await.is_err());
        let decision = Decision {
            status: ProposalStatus::Refused,
        };
        assert!(
            decide(State(c.clone()), Path("duplicate".into()), Json(decision))
                .await
                .is_err()
        );
        assert_eq!(file(&c).load_or_default().await.unwrap(), records);
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
