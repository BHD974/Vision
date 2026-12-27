//! Read-only verification of delegated ARR selections using the human-review checks.
use super::*;
use crate::gateway::operation::Operation;

/// Provider evidence bound to a confirmation, not an execution authorization.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(in crate::gateway) struct ArrEvidence {
    pub(in crate::gateway) title: String,
    pub(in crate::gateway) root_folder: String,
    pub(in crate::gateway) quality_profile: String,
}

pub(super) fn selected_seasons_exist(candidate: &Value, seasons: &[u32]) -> bool {
    let Some(rows) = candidate["seasons"].as_array() else {
        return false;
    };
    let mut seen = std::collections::HashSet::new();
    if rows.iter().any(|row| {
        row["seasonNumber"]
            .as_u64()
            .is_none_or(|number| !seen.insert(number))
    }) {
        return false;
    }
    seasons
        .iter()
        .all(|number| seen.contains(&u64::from(*number)))
}

/// Returns evidence only for verified Radarr/Sonarr choices; other providers are not yet wired.
pub(in crate::gateway) async fn validate_operation(
    c: &Shared,
    intent: &Operation,
) -> Result<Option<ArrEvidence>, ApiError> {
    let (kind, external_id, root_folder_id, quality_profile_id, media, source) = match intent {
        Operation::FilmAdd {
            tmdb_id,
            root_folder_id,
            quality_profile_id,
            ..
        } => (
            ProposalKind::FilmAdd,
            *tmdb_id,
            *root_folder_id,
            *quality_profile_id,
            "movie",
            "tmdb",
        ),
        Operation::SeriesAdd {
            tvdb_id,
            root_folder_id,
            quality_profile_id,
            ..
        } => (
            ProposalKind::SeriesAdd,
            *tvdb_id,
            *root_folder_id,
            *quality_profile_id,
            "series",
            "tvdb",
        ),
        _ => return Ok(None),
    };
    let target = ProposalTarget {
        media_type: media.into(),
        external_id,
        source: source.into(),
    };
    let choice = ArrDraftChoice {
        root_folder_id,
        quality_profile_id,
    };
    let settings = match kind {
        ProposalKind::FilmAdd => c.settings.read().await.clone(),
        ProposalKind::SeriesAdd => c.sonarr.read().await.clone(),
        _ => None,
    }
    .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "ARR non configuré"))?;
    let result = tokio::time::timeout(std::time::Duration::from_secs(25), async {
        let client = ArrClient::new(&settings, c.network_policy).await?;
        let (candidate, root_folder, quality_profile) =
            checked_choice(&client, kind, &target, &choice).await?;
        let seasons_valid = match intent {
            Operation::SeriesAdd { seasons, .. } => selected_seasons_exist(&candidate, seasons),
            _ => true,
        };
        if !seasons_valid {
            return Err(error(StatusCode::CONFLICT, "Saisons ARR non vérifiées"));
        }
        let title = candidate["title"]
            .as_str()
            .ok_or_else(|| error(StatusCode::CONFLICT, "Titre ARR non vérifié"))?
            .to_owned();
        Ok(ArrEvidence {
            title,
            root_folder,
            quality_profile,
        })
    })
    .await
    .map_err(|_| error(StatusCode::GATEWAY_TIMEOUT, "Vérification ARR expirée"))??;
    // The existing attempt ledger also blocks preparation after an uncertain human dispatch.
    let _guard = c.gateway.approval_lock.lock().await;
    let records = load(c, crate::security::session::now()).await?;
    if prior_execution_exists(&records, "", &target) {
        return Err(error(
            StatusCode::CONFLICT,
            "Tentative préalable pour cette cible",
        ));
    }
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_season_selection_requires_complete_unique_provider_evidence() {
        let good = json!({"seasons":[{"seasonNumber":0},{"seasonNumber":1},{"seasonNumber":2}]});
        assert!(selected_seasons_exist(&good, &[0, 2]));
        assert!(!selected_seasons_exist(&good, &[3]));
        assert!(!selected_seasons_exist(&json!({}), &[1]));
        let duplicate = json!({"seasons":[{"seasonNumber":1},{"seasonNumber":1}]});
        assert!(!selected_seasons_exist(&duplicate, &[1]));
        let malformed = json!({"seasons":[{"seasonNumber":1},{"seasonNumber":"2"}]});
        assert!(!selected_seasons_exist(&malformed, &[1]));
    }
}
