//! Delegated selection uses the same provider POST, inbox and receipt as human review.
use super::*;
use crate::arr_client::{ArrClient, ReadErrors};
use crate::gateway::arr_failure::ArrFailure;
use crate::gateway::operation_confirmation::Consent;
use crate::gateway::{auth::GrantedCredential, operation::Operation};
use crate::release_validation::{grab_identity, identity};
use crate::security::session::now;

const ERRORS: ReadErrors = ReadErrors {
    transport: "Lecture ARR indisponible",
    status: "Vérification ARR refusée",
    json: "Données ARR invalides",
};

pub(crate) struct Grant {
    consent: Consent,
    reserved: Arc<std::sync::atomic::AtomicBool>,
    origin: GrantedOrigin,
    credential: GrantedCredential,
}

pub(in crate::gateway) fn allowed(
    settings: &GatewaySettings,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    forced: bool,
) -> bool {
    let has = |scope| credential.still_authorized(settings, origin, scope);
    settings.mcp_enabled
        && has("mcp")
        && has("libraries")
        && has("execute_arr_grab")
        && (!forced || has("execute_arr_override"))
}

fn target(selection: &Selection) -> (&'static str, u64, u64, &str) {
    match selection {
        Selection::Radarr {
            movie_id,
            reference,
        } => ("radarr", *movie_id, 0, reference),
        Selection::Sonarr {
            series_id,
            episode_id,
            reference,
        } => ("sonarr", *series_id, *episode_id, reference),
    }
}

fn file_state(media: &Value, selection: &Selection) -> Result<Value, ApiError> {
    let (_, parent, child, _) = target(selection);
    let file = match selection {
        Selection::Radarr { .. } if media["id"] == parent => &media["movieFileId"],
        Selection::Sonarr { .. } if media["id"] == child && media["seriesId"] == parent => {
            &media["episodeFileId"]
        }
        _ => return Err(ArrFailure::IdentityMismatch.response()),
    };
    let present = media["hasFile"].as_bool().ok_or_else(conflict)?;
    let id = file.as_u64().ok_or_else(conflict)?;
    if present != (id > 0) {
        return Err(conflict());
    }
    let mut state = json!({"hasFile":present,"fileId":id});
    if child != 0 {
        let season = media["seasonNumber"].as_u64().ok_or_else(conflict)?;
        state["seasonNumber"] = json!(season);
        for field in [
            "episodeNumber",
            "absoluteEpisodeNumber",
            "sceneSeasonNumber",
            "sceneEpisodeNumber",
            "sceneAbsoluteEpisodeNumber",
        ] {
            if !media[field].is_null() && !media[field].is_u64() {
                return Err(conflict());
            }
            state[field] = json!(media[field].as_u64());
        }
        state["unverifiedSceneNumbering"] = json!(media["unverifiedSceneNumbering"].as_bool());
    }
    Ok(state)
}

pub(in crate::gateway) async fn preview(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    selection: &Selection,
    forced: bool,
) -> Result<Value, ApiError> {
    let settings = c.gateway.settings.read().await;
    if !allowed(&settings, origin, credential, forced) {
        return Err(ArrFailure::PermissionDenied.response());
    }
    drop(settings);
    let mut row = mcp::review_checked(c.clone(), origin.clone(), json!(selection)).await?;
    if row["arrRejected"] != forced {
        return Err(ArrFailure::ConsentMismatch.response());
    }
    if forced && row["overrideEligible"] != true {
        return Err(ArrFailure::RejectionIneligible.response());
    }
    let (_, parent, child, _) = target(selection);
    let (store, path) = match selection {
        Selection::Radarr { .. } => (&c.settings, format!("/api/v3/movie/{parent}")),
        Selection::Sonarr { .. } => (&c.sonarr, format!("/api/v3/episode/{child}")),
    };
    let current = store.read().await.clone().ok_or_else(conflict)?;
    let client = ArrClient::new(&current, c.network_policy).await?;
    let media = client
        .get_json(&path, ERRORS)
        .await
        .map_err(|_| ArrFailure::ProviderUnavailable.response())?;
    row["localFile"] = file_state(&media, selection)?;
    let valid_title = |title: &&str| {
        !title.trim().is_empty() && title.len() <= 512 && !title.chars().any(char::is_control)
    };
    let title = media["title"].as_str().filter(valid_title);
    row["mediaTarget"] = if child == 0 {
        json!({"source":"radarr","movieId":parent,"title":title})
    } else {
        let series: Value = client
            .get_json(&format!("/api/v3/series/{parent}"), ERRORS)
            .await
            .map_err(|_| ArrFailure::ProviderUnavailable.response())?;
        if series["id"] != parent {
            return Err(ArrFailure::IdentityMismatch.response());
        }
        json!({"source":"sonarr","seriesId":parent,"episodeId":child,
            "seriesTitle":series["title"].as_str().filter(valid_title),
            "episodeTitle":title,"seasonNumber":row["localFile"]["seasonNumber"],
            "episodeNumber":media["episodeNumber"].as_u64()})
    };
    Ok(row)
}

fn queue_clear(data: &Value, selection: &Selection) -> bool {
    let Some(rows) = data["records"].as_array() else {
        return false;
    };
    let (_, parent, child, _) = target(selection);
    data["totalRecords"].as_u64() == Some(rows.len() as u64)
        && rows.iter().all(|row| match selection {
            Selection::Radarr { .. } => row["movieId"]
                .as_u64()
                .is_some_and(|m| m > 0 && m != parent),
            Selection::Sonarr { .. } => row["seriesId"].as_u64().is_some_and(|s| {
                let other = row["episodeId"]
                    .as_u64()
                    .is_some_and(|e| e > 0 && e != child);
                s > 0 && (s != parent || other)
            }),
        })
}

pub(super) async fn check_overlap(
    c: &Shared,
    records: &[Proposal],
    selection: &Selection,
    created: u64,
) -> Result<(), ApiError> {
    let reviews = observation::review::load_reviews(c).await?;
    let (source, parent, child, _) = target(selection);
    for record in records.iter().filter(|r| r.release_attempt.is_some()) {
        let prior = record.input.release.as_ref().ok_or_else(conflict)?;
        let (s, p, e, _) = target(prior);
        if (source, parent, child) == (s, p, e) {
            let review = observation::review::project(record, &reviews);
            if !submitted(record)
                || review["observation"] != "import_observed"
                || review["reviewedAt"].as_u64().is_none_or(|at| at >= created)
            {
                return Err(conflict());
            }
        }
    }
    Ok(())
}

impl Grant {
    fn select<'a>(
        &self,
        provider: &RadarrSettings,
        releases: &'a Value,
        selection: &Selection,
        forced: bool,
        media: &Value,
    ) -> Result<&'a Value, ApiError> {
        let (source, parent, child, reference) = target(selection);
        let scope = release_review::scope(&self.origin.0, source, parent, child, provider);
        let rows = releases.as_array().ok_or_else(conflict)?;
        let mut matches = rows.iter().filter(|row| {
            let mut projected = (*row).clone();
            if !projected.is_object() {
                return false;
            }
            projected["quality"] = row["quality"]["quality"]["name"].clone();
            projected["comparisonEligible"] = json!(true);
            projected["grabAvailable"] = json!(!forced);
            mcp::candidate_reference(&scope, &projected).as_deref() == Some(reference)
        });
        let row = matches
            .next()
            .ok_or_else(|| ArrFailure::SelectionChanged.response())?;
        let identity = grab_identity(row).ok_or_else(conflict)?;
        let unique = rows
            .iter()
            .filter(|r| grab_identity(r) == Some(identity))
            .count()
            == 1;
        if !identity::matches(row, parent, child)
            || child != 0 && !identity::matches_episode_numbers(row, media)
            || !unique
            || matches.next().is_some()
        {
            return Err(ArrFailure::IdentityMismatch.response());
        }
        let mut policy = row.clone();
        policy["comparisonEligible"] = json!(true);
        if row["rejected"] != forced
            || (!row["shouldOverride"].is_null() && row["shouldOverride"] != false)
            || row["downloadAllowed"] != true
            || row["temporarilyRejected"] != false
            || row["approved"].as_bool() != Some(!forced)
            || crate::prowlarr_verification::has_zero_seed_torrent(row)
            || forced
                && (self.consent.view["overrideEligible"] != true
                    || self.consent.view["overrideReasons"] != mcp::override_reasons(&policy)
                    || self.consent.view["overrideReasons"].is_null())
        {
            return Err(conflict());
        }
        Ok(row)
    }

    /// Reserves only after the provider supplied a unique, fresh release.
    pub(crate) async fn reserve<'a>(
        &self,
        c: &Shared,
        provider: &RadarrSettings,
        client: &ArrClient<'_>,
        releases: &'a Value,
        media: &Value,
    ) -> Result<&'a Value, ApiError> {
        let proof = &self.consent;
        let Operation::ReleaseGrab {
            selection,
            accept_profile_score,
        } = &proof.intent
        else {
            return Err(conflict());
        };
        let row = self.select(provider, releases, selection, *accept_profile_score, media)?;
        let path = "/api/v3/queue?page=1&pageSize=100";
        let queue = client.get_json(path, ERRORS).await?;
        let (_, parent, child, _) = target(selection);
        let path = if child == 0 {
            format!("/api/v3/movie/{parent}")
        } else {
            format!("/api/v3/episode/{child}")
        };
        let latest = client.get_json(&path, ERRORS).await?;
        if !queue_clear(&queue, selection)
            || child != 0 && !identity::matches_episode_numbers(row, &latest)
            || file_state(media, selection)? != proof.view["localFile"]
            || file_state(&latest, selection)? != proof.view["localFile"]
        {
            return Err(conflict());
        }
        let _guard = c.gateway.approval_lock.lock().await;
        let settings = c.gateway.settings.read().await;
        let store = match selection {
            Selection::Radarr { .. } => &c.settings,
            Selection::Sonarr { .. } => &c.sonarr,
        };
        let current = store.read().await;
        let active = current.as_ref().ok_or_else(conflict)?;
        let mut records = load(c, now()).await?;
        let identity = json!([provider.url, row["indexerId"], row["guid"]]);
        let fingerprint = digest_token(&identity.to_string());
        check_overlap(c, &records, selection, proof.created).await?;
        let forced = *accept_profile_score;
        let authorized = allowed(&settings, &self.origin, &self.credential, forced);
        let time = now();
        if !authorized {
            return Err(ArrFailure::PermissionDenied.response());
        }
        if time >= proof.expires {
            return Err(ArrFailure::ConfirmationExpired.response());
        }
        if time < proof.created
            || active.url != provider.url
            || active.api_key != provider.api_key
            || !make_room(&mut records, MAX_RECORDS, time)
        {
            return Err(conflict());
        }
        let details = json!({"intent":proof.intent,"binding":proof.binding,"selection":proof.view});
        let title = proof.view["title"].as_str().ok_or_else(conflict)?;
        records.push(Proposal {
            id: proof.id.clone(),
            origin: self.origin.0.clone(),
            input: ProposalInput {
                kind: ProposalKind::QualityReview,
                title: title.into(),
                justification: "Téléchargement confirmé en conversation".into(),
                consequences: details.to_string(),
                target: None,
                seasons: None,
                constraints: None,
                release: Some(selection.clone()),
            },
            created_at: proof.created,
            expires_at: proof.expires,
            status: ProposalStatus::Attested,
            decided_at: None,
            execution_attempted_at: Some(time),
            execution_request_id: None,
            portainer_record: None,
            release_attempt: Some(Attempt {
                fingerprint,
                submitted: false,
                queue_observed: None,
                transfer_ref: None,
            }),
        });
        validate_attempt_records(&records)?;
        file(c).save(&records).await.map_err(|_| storage_error())?;
        self.reserved
            .store(true, std::sync::atomic::Ordering::Release);
        Ok(row)
    }
}

pub(in crate::gateway) async fn send(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    consent: Consent,
    reserved: Arc<std::sync::atomic::AtomicBool>,
) -> Result<Value, ApiError> {
    let Operation::ReleaseGrab { selection, .. } = &consent.intent else {
        return Err(conflict());
    };
    let (_, parent, child, _) = target(selection);
    let id = consent.id.clone();
    let choice = Choice::Delegated(Box::new(Grant {
        consent,
        reserved,
        origin: origin.clone(),
        credential: credential.clone(),
    }));
    let Json(result) = if child == 0 {
        manual_grab::movie(c.clone(), parent, choice).await?
    } else {
        manual_grab::episode(c.clone(), parent, child, choice).await?
    };
    save_submission(c, &id, &result).await?;
    Ok(
        json!({"status":"submitted","confirmation_id":id,"execution":result,
        "human_approval_verified":false,"authorization_source":"assistant_attestation"}),
    )
}

pub(in crate::gateway) async fn status(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    item: &Proposal,
    mut result: Value,
) -> Result<Value, ApiError> {
    let details: Value = serde_json::from_str(&item.input.consequences).map_err(|_| conflict())?;
    let saved = details["intent"].clone();
    let intent: Operation = serde_json::from_value(saved).map_err(|_| conflict())?;
    let binding = operation_confirmation::installation_binding(c, credential, &intent).await?;
    let forced = operation_confirmation::grab::forced(&intent)?;
    let check = || operation_confirmation::grab::authorized(c, origin, credential, forced);
    if details["binding"] != json!(binding) || !check().await {
        return Err(conflict());
    }
    let view = observation::inspect(State(c.clone()), Path(item.id.clone())).await;
    let current = operation_confirmation::installation_binding(c, credential, &intent).await?;
    if !check().await || current != binding {
        return Err(conflict());
    }
    result["transferObservation"] = match view {
        Ok(Json(value)) => value["observation"].clone(),
        Err(_) => json!("unverified"),
    };
    result["retryAllowed"] = json!(false);
    Ok(result)
}

#[cfg(test)]
#[path = "approval_grab_tests.rs"]
mod tests;
