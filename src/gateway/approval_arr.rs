//! Authenticated ARR checks and human-only dispatch for assistant proposals.
use super::*;
use crate::arr_client::{ArrClient, ReadErrors};

const ERRORS: ReadErrors = ReadErrors {
    transport: "Service ARR inaccessible",
    status: "Inventaire ARR refuse",
    json: "Inventaire ARR invalide",
};

fn valid_local_id(item: &Value) -> bool {
    item.get("id")
        .and_then(Value::as_u64)
        .is_some_and(|id| id > 0)
}

fn matches_identity(kind: ProposalKind, target: &ProposalTarget, item: &Value) -> bool {
    let field = match kind {
        ProposalKind::FilmAdd => "tmdbId",
        ProposalKind::SeriesAdd => "tvdbId",
        _ => return false,
    };
    item.get(field).and_then(Value::as_u64) == Some(target.external_id) && valid_local_id(item)
}

/// Conservative availability: a single verified existing identity, no write.
fn inspect_catalog(kind: ProposalKind, target: &ProposalTarget, items: &[Value]) -> &'static str {
    if items.iter().any(|item| !valid_local_id(item)) {
        return "unverified_catalog";
    }
    let field = match kind {
        ProposalKind::FilmAdd => "tmdbId",
        ProposalKind::SeriesAdd => "tvdbId",
        _ => return "unverified_catalog",
    };
    let mut local_ids = std::collections::HashSet::new();
    let mut external_ids = std::collections::HashSet::new();
    let count = items
        .iter()
        .filter(|item| matches_identity(kind, target, item))
        .count();
    if count > 1 {
        return "ambiguous_local_identity";
    }
    for item in items {
        let Some(local) = item.get("id").and_then(Value::as_u64) else {
            return "unverified_catalog";
        };
        let Some(external) = item.get(field).and_then(Value::as_u64) else {
            return "unverified_catalog";
        };
        if external == 0 || !local_ids.insert(local) || !external_ids.insert(external) {
            return "unverified_catalog";
        }
    }
    match count {
        0 => "absent_from_local_catalog",
        1 => "already_in_local_catalog",
        _ => "ambiguous_local_identity",
    }
}

/// Validates a complete, bounded list of provider choice IDs and labels.
pub(in crate::gateway) fn review_options(items: &[Value], text_field: &str) -> Vec<Value> {
    let mut ids = std::collections::HashSet::new();
    if items.len() > 200 {
        return Vec::new();
    }
    let mut options = Vec::new();
    for item in items {
        let Some(id) = item.get("id").and_then(Value::as_u64).filter(|id| *id > 0) else {
            return Vec::new();
        };
        let Some(name) = item.get(text_field).and_then(Value::as_str).filter(|name| {
            !name.trim().is_empty() && name.len() <= 1024 && !name.chars().any(char::is_control)
        }) else {
            return Vec::new();
        };
        if !ids.insert(id) {
            return Vec::new();
        }
        options.push(json!({"id":id,"name":name}));
    }
    options
}

/// Read-only authenticated human-session preflight. It cannot authorize an add.
pub(crate) async fn preflight_arr(
    State(c): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let now = crate::security::session::now();
    let records = load(&c, now).await?;
    let item = records
        .iter()
        .find(|item| item.id == id)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Proposition introuvable"))?;
    let settings = c.gateway.settings.read().await;
    let target =
        arr_review_target(item, now).filter(|_| origin_can_execute(&settings, &item.origin));
    let Some(target) = target else {
        return Err(error(StatusCode::CONFLICT, "Proposition ARR non eligible"));
    };
    if prior_execution_exists(&records, &id, target) {
        return Err(error(
            StatusCode::CONFLICT,
            "Tentative préalable pour cette cible",
        ));
    }
    let kind = item.input.kind;
    let service_settings = match kind {
        ProposalKind::FilmAdd => c.settings.read().await.clone(),
        ProposalKind::SeriesAdd => c.sonarr.read().await.clone(),
        _ => None,
    }
    .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "ARR non configure"))?;
    drop(settings);
    drop(_guard);
    let client = ArrClient::new(&service_settings, c.network_policy).await?;
    let path = if kind == ProposalKind::FilmAdd {
        "/api/v3/movie"
    } else {
        "/api/v3/series"
    };
    let catalog: Vec<Value> = client.get_json(path, ERRORS).await?;
    let availability = inspect_catalog(kind, target, &catalog);
    // Options come from the configured ARR instance, not the proposing assistant.
    let (root_folders, quality_profiles) = if availability == "absent_from_local_catalog" {
        let roots: Vec<Value> = client.get_json("/api/v3/rootfolder", ERRORS).await?;
        let profiles: Vec<Value> = client.get_json("/api/v3/qualityprofile", ERRORS).await?;
        (
            review_options(&roots, "path"),
            review_options(&profiles, "name"),
        )
    } else {
        (Vec::new(), Vec::new())
    };

    check_review(&c, item, target).await?;
    Ok(Json(json!({
        "proposalId":item.id,
        "reviewPhase":"approved_not_executed",
        "target":target,
        "availability":availability,
        "verifiedLocalIdentity":availability == "already_in_local_catalog",
        "rootFolders":root_folders,
        "qualityProfiles":quality_profiles,
        "readyForHumanConfirmation":false,
        "humanSessionRequired":true,
        "gatewayExecutionAllowed":false,
        "executionAllowed":false,
        "readOnly":true,
        "requiresSeparateExecutionAuthorization":true
    })))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ArrDraftChoice {
    root_folder_id: u64,
    quality_profile_id: u64,
}

fn selected_option(items: &[Value], id: u64) -> Option<&str> {
    if id == 0 {
        return None;
    }
    let mut matched = items
        .iter()
        .filter(|item| item.get("id").and_then(Value::as_u64) == Some(id));
    let found = matched.next()?;
    if matched.next().is_some() {
        return None;
    }
    found.get("name").and_then(Value::as_str)
}

fn lookup_identity(kind: ProposalKind, target: &ProposalTarget, item: &Value) -> bool {
    let field = match kind {
        ProposalKind::FilmAdd => "tmdbId",
        ProposalKind::SeriesAdd => "tvdbId",
        _ => return false,
    };
    item.get(field).and_then(Value::as_u64) == Some(target.external_id)
        && item
            .get("title")
            .and_then(Value::as_str)
            .is_some_and(|title| {
                !title.trim().is_empty()
                    && title.len() <= 512
                    && !title.chars().any(char::is_control)
            })
        && item.get("id").is_none_or(|id| id.as_u64() == Some(0))
}

async fn checked_choice(
    client: &ArrClient<'_>,
    kind: ProposalKind,
    target: &ProposalTarget,
    choice: &ArrDraftChoice,
) -> Result<(Value, String, String), ApiError> {
    let catalog_path = if kind == ProposalKind::FilmAdd {
        "/api/v3/movie"
    } else {
        "/api/v3/series"
    };
    let catalog: Vec<Value> = client.get_json(catalog_path, ERRORS).await?;
    if inspect_catalog(kind, target, &catalog) != "absent_from_local_catalog" {
        return Err(error(
            StatusCode::CONFLICT,
            "Média déjà présent ou catalogue ambigu",
        ));
    }
    let roots: Vec<Value> = client.get_json("/api/v3/rootfolder", ERRORS).await?;
    let profiles: Vec<Value> = client.get_json("/api/v3/qualityprofile", ERRORS).await?;
    let roots = review_options(&roots, "path");
    let profiles = review_options(&profiles, "name");
    let root = selected_option(&roots, choice.root_folder_id)
        .ok_or_else(|| error(StatusCode::CONFLICT, "Dossier ARR non disponible"))?;
    let profile = selected_option(&profiles, choice.quality_profile_id)
        .ok_or_else(|| error(StatusCode::CONFLICT, "Profil qualité non disponible"))?;
    let (lookup_path, term) = if kind == ProposalKind::FilmAdd {
        (
            "/api/v3/movie/lookup",
            format!("tmdb:{}", target.external_id),
        )
    } else {
        (
            "/api/v3/series/lookup",
            format!("tvdb:{}", target.external_id),
        )
    };
    let candidates: Vec<Value> = client
        .get_json_with_text_query(lookup_path, &[("term", term.as_str())], ERRORS)
        .await?;
    if candidates.len() != 1 || !lookup_identity(kind, target, &candidates[0]) {
        return Err(error(
            StatusCode::CONFLICT,
            "Identité du média ARR non vérifiée",
        ));
    }
    Ok((candidates[0].clone(), root.to_owned(), profile.to_owned()))
}

/// Human-session draft verification; no addition, no saved choices, no authorization.
pub(crate) async fn validate_arr_draft(
    State(c): State<Shared>,
    Path(id): Path<String>,
    Json(choice): Json<ArrDraftChoice>,
) -> Result<Json<Value>, ApiError> {
    if choice.root_folder_id == 0 || choice.quality_profile_id == 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Sélection ARR invalide"));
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
    if prior_execution_exists(&records, &id, target) {
        return Err(error(
            StatusCode::CONFLICT,
            "Tentative préalable pour cette cible",
        ));
    }
    let service_settings = match item.input.kind {
        ProposalKind::FilmAdd => c.settings.read().await.clone(),
        ProposalKind::SeriesAdd => c.sonarr.read().await.clone(),
        _ => None,
    }
    .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "ARR non configuré"))?;
    drop(settings);
    drop(_guard);
    let client = ArrClient::new(&service_settings, c.network_policy).await?;
    let (candidate, root, profile) =
        checked_choice(&client, item.input.kind, target, &choice).await?;
    check_review(&c, item, target).await?;
    Ok(Json(json!({
        "proposalId":item.id,
        "reviewPhase":"approved_not_executed",
        "target":target,
        "verifiedTitle":candidate["title"],
        "availability":"absent_from_local_catalog",
        "selectedRootFolder":{"id":choice.root_folder_id,"name":root},
        "selectedQualityProfile":{"id":choice.quality_profile_id,"name":profile},
        "validated":true,
        "readOnly":true,
        "humanSessionRequired":true,
        "gatewayExecutionAllowed":false,
        "executionAllowed":false,
        "readyForHumanConfirmation":false
    })))
}

// Recheck the decision and the origin after network reads, before returning review data.
async fn check_review(
    c: &Shared,
    original: &Proposal,
    target: &ProposalTarget,
) -> Result<(), ApiError> {
    let _guard = c.gateway.approval_lock.lock().await;
    let records = load(c, crate::security::session::now()).await?;
    let settings = c.gateway.settings.read().await;
    ensure_current(&records, &settings, original, target)
}

fn ensure_current(
    records: &[Proposal],
    settings: &GatewaySettings,
    original: &Proposal,
    target: &ProposalTarget,
) -> Result<(), ApiError> {
    let now = crate::security::session::now();
    let valid = records.iter().any(|item| {
        item.id == original.id
            && item.origin == original.origin
            && item.input.kind == original.input.kind
            && item.decided_at == original.decided_at
            && arr_review_target(item, now) == Some(target)
    });
    if !valid
        || !origin_can_execute(settings, &original.origin)
        || prior_execution_exists(records, &original.id, target)
    {
        return Err(error(StatusCode::CONFLICT, "Proposition ARR non éligible"));
    }
    Ok(())
}

#[path = "approval_arr_operation.rs"]
mod operation;
pub(in crate::gateway) use operation::{validate_operation, ArrEvidence};

#[path = "approval_arr_delegated.rs"]
mod delegated;
pub(in crate::gateway) use delegated::{execute_delegated_film, FilmConfirmation};

#[path = "approval_arr_dispatch.rs"]
mod dispatch;
pub(crate) use dispatch::execute_arr;

#[cfg(test)]
#[path = "approval_arr_tests.rs"]
mod tests;
