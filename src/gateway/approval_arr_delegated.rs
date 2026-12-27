//! Attested Radarr and Sonarr additions sharing the durable human execution ledger.
use super::*;
use crate::gateway::{
    auth::{GrantedCredential, GrantedOrigin},
    operation::{Operation, SeriesType},
};

/// An authenticated, already consumed confirmation; never accepted from JSON.
pub(in crate::gateway) struct FilmConfirmation {
    pub(in crate::gateway) id: String,
    pub(in crate::gateway) intent: Operation,
    pub(in crate::gateway) evidence: ArrEvidence,
    pub(in crate::gateway) installation_binding: Vec<u8>,
    pub(in crate::gateway) expires_at: u64,
}

fn film_payload(intent: &Operation, title: &str, root: &str) -> Option<Value> {
    let Operation::FilmAdd {
        tmdb_id,
        quality_profile_id,
        monitored,
        ..
    } = intent
    else {
        return None;
    };
    Some(json!({
        "title":title,"tmdbId":tmdb_id,"rootFolderPath":root,
        "qualityProfileId":quality_profile_id,"monitored":monitored,
        "minimumAvailability":"released","addOptions":{"searchForMovie":false}
    }))
}

fn series_payload(intent: &Operation, candidate: &Value, root: &str) -> Option<Value> {
    let Operation::SeriesAdd {
        tvdb_id,
        quality_profile_id,
        series_type,
        seasons,
        ..
    } = intent
    else {
        return None;
    };
    if !super::operation::selected_seasons_exist(candidate, seasons) {
        return None;
    }
    let rows = candidate["seasons"].as_array()?;
    let selected: Vec<Value> = rows
        .iter()
        .map(|row| {
            let number = row["seasonNumber"].as_u64().unwrap_or(u64::MAX);
            json!({"seasonNumber":number,
                "monitored":seasons.iter().any(|season| u64::from(*season) == number)})
        })
        .collect();
    let series_type = match series_type {
        SeriesType::Standard => "standard",
        SeriesType::Anime => "anime",
        SeriesType::Daily => "daily",
    };
    Some(json!({
        "title":candidate["title"],"tvdbId":tvdb_id,"rootFolderPath":root,
        "qualityProfileId":quality_profile_id,"monitored":true,
        "seasonFolder":true,"seriesType":series_type,"seasons":selected,
        "addOptions":{"searchForMissingEpisodes":false,
            "searchForCutoffUnmetEpisodes":false}
    }))
}

/// Revalidates the signed selection, persists an attempt, then sends one POST.
pub(in crate::gateway) async fn execute_delegated_film(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    proof: FilmConfirmation,
) -> Result<Value, ApiError> {
    let (kind, external_id, root_folder_id, quality_profile_id, service, path, media, source) =
        match &proof.intent {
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
                "radarr-installation-v1",
                "/api/v3/movie",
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
                "sonarr-installation-v1",
                "/api/v3/series",
                "series",
                "tvdb",
            ),
            _ => return Err(error(StatusCode::FORBIDDEN, "Opération non déléguée")),
        };
    let store = if kind == ProposalKind::FilmAdd {
        &c.settings
    } else {
        &c.sonarr
    };
    let settings = store
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "ARR non configuré"))?;
    let binding = credential
        .confirmation_mac(
            &serde_json::to_vec(&(service, &settings.url, &settings.api_key))
                .map_err(|_| storage_error())?,
        )
        .ok_or_else(storage_error)?;
    if !crate::security::session::constant_time_eq(&binding, &proof.installation_binding) {
        return Err(error(StatusCode::CONFLICT, "Configuration ARR modifiée"));
    }
    let target = ProposalTarget {
        media_type: media.into(),
        external_id,
        source: source.into(),
    };
    let choice = ArrDraftChoice {
        root_folder_id,
        quality_profile_id,
    };
    let client = ArrClient::new(&settings, c.network_policy).await?;
    let (candidate, root, profile) = checked_choice(&client, kind, &target, &choice).await?;
    if candidate["title"].as_str() != Some(proof.evidence.title.as_str())
        || root != proof.evidence.root_folder
        || profile != proof.evidence.quality_profile
    {
        return Err(error(StatusCode::CONFLICT, "Sélection ARR modifiée"));
    }
    let payload = if kind == ProposalKind::FilmAdd {
        film_payload(&proof.intent, &proof.evidence.title, &root)
    } else {
        series_payload(&proof.intent, &candidate, &root)
    }
    .ok_or_else(|| error(StatusCode::CONFLICT, "Sélection ARR non vérifiée"))?;
    let now = crate::security::session::now();
    let item = Proposal {
        id: proof.id.clone(),
        origin: origin.0.clone(),
        input: ProposalInput {
            kind,
            title: proof.evidence.title,
            justification: "Confirmation conversationnelle attestée par l’assistant".into(),
            consequences: payload.to_string(),
            target: Some(target.clone()),
            seasons: None,
            constraints: None,
            release: None,
        },
        created_at: now,
        expires_at: proof.expires_at,
        status: ProposalStatus::Attested,
        decided_at: None,
        execution_attempted_at: None,
        execution_request_id: None,
        release_attempt: None,
        portainer_record: None,
    };
    let attempted_at = reserve_delegated(c, origin, credential, item, &settings).await?;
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
    if kind == ProposalKind::SeriesAdd && !series_receipt_matches(&payload, &result) {
        return Err(error(StatusCode::BAD_GATEWAY, "Résultat Sonarr incertain"));
    }
    let request_id = result["id"].as_u64().ok_or_else(storage_error)?;
    let Json(receipt) = record_receipt(c, &proof.id, attempted_at, request_id).await?;
    Ok(json!({"status":"submitted","confirmation_id":proof.id,
        "authorization_source":"assistant_attestation","human_approval_verified":false,
        "execution":receipt["execution"]}))
}

fn series_receipt_matches(payload: &Value, result: &Value) -> bool {
    if result["seriesType"] != payload["seriesType"] {
        return false;
    }
    let (Some(expected), Some(actual)) =
        (payload["seasons"].as_array(), result["seasons"].as_array())
    else {
        return false;
    };
    expected.len() == actual.len()
        && expected.iter().all(|season| {
            actual
                .iter()
                .filter(|row| row["seasonNumber"] == season["seasonNumber"])
                .count()
                == 1
                && actual.iter().any(|row| {
                    row["seasonNumber"] == season["seasonNumber"]
                        && row["monitored"] == season["monitored"]
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delegated_payload_preserves_monitor_choice_without_search() {
        let intent = Operation::FilmAdd {
            tmdb_id: 42,
            root_folder_id: 1,
            quality_profile_id: 2,
            monitored: false,
        };
        let body = film_payload(&intent, "Demo", "/movies").unwrap();
        assert_eq!(body["tmdbId"], 42);
        assert_eq!(body["qualityProfileId"], 2);
        assert_eq!(body["monitored"], false);
        assert_eq!(body["addOptions"]["searchForMovie"], false);
    }

    #[test]
    fn series_payload_and_receipt_preserve_only_selected_seasons() {
        let intent = Operation::SeriesAdd {
            tvdb_id: 42,
            root_folder_id: 1,
            quality_profile_id: 2,
            series_type: SeriesType::Anime,
            seasons: vec![0, 2],
        };
        let candidate = json!({"title":"Demo","seasons":[
            {"seasonNumber":0},{"seasonNumber":1},{"seasonNumber":2}]});
        let body = series_payload(&intent, &candidate, "/series").unwrap();
        assert_eq!(body["seriesType"], "anime");
        assert_eq!(body["seasons"][0]["monitored"], true);
        assert_eq!(body["seasons"][1]["monitored"], false);
        assert_eq!(body["seasons"][2]["monitored"], true);
        assert_eq!(body["addOptions"]["searchForMissingEpisodes"], false);
        assert_eq!(body["addOptions"]["searchForCutoffUnmetEpisodes"], false);
        assert!(series_receipt_matches(&body, &body));
        let mut changed = body.clone();
        changed["seasons"][1]["monitored"] = json!(true);
        assert!(!series_receipt_matches(&body, &changed));
        assert!(series_payload(&intent, &json!({}), "/series").is_none());
    }
}
