//! Read-only inspection of current provider state, never proof of causation.
use super::*;
use crate::arr_client::{ArrClient, ReadErrors};
use crate::gateway::release_review::Selection;
use axum::{routing::get, Router};

const ERRORS: ReadErrors = ReadErrors {
    transport: "Service de suivi inaccessible",
    status: "Lecture de suivi refusée",
    json: "Réponse de suivi invalide",
};
const WAIT: std::time::Duration = std::time::Duration::from_secs(12);

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Observation {
    Observed,
    ImportObserved,
    NotObserved,
    Ambiguous,
    Unverified,
}

fn positive_id(value: &Value) -> Option<u64> {
    value.as_u64().filter(|id| *id > 0)
}

fn catalog(rows: &[Value], field: &str, identity: &Value, receipt: Option<u64>) -> Observation {
    let mut ids = std::collections::HashSet::new();
    let mut matches = Vec::new();
    for row in rows {
        let Some(id) = positive_id(&row["id"]) else {
            return Observation::Unverified;
        };
        let external = &row[field];
        if external.is_null() || !ids.insert(id) {
            return Observation::Ambiguous;
        }
        let same = if field == "foreignArtistId" {
            external
                .as_str()
                .zip(identity.as_str())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        } else {
            if positive_id(external).is_none() {
                return Observation::Unverified;
            }
            external == identity
        };
        if field == "foreignArtistId" && external.as_str().is_none_or(str::is_empty) {
            return Observation::Unverified;
        }
        if same {
            matches.push(id);
        } else if receipt == Some(id) {
            return Observation::Ambiguous;
        }
    }
    match matches.as_slice() {
        [] => Observation::NotObserved,
        [id] if receipt.is_none_or(|value| value == *id) => Observation::Observed,
        _ => Observation::Ambiguous,
    }
}

fn seerr_request(item: &Proposal, row: &Value) -> bool {
    let Some(target) = &item.input.target else {
        return false;
    };
    let kind = match target.media_type.as_str() {
        "movie" => "movie",
        "series" => "tv",
        _ => return false,
    };
    if positive_id(&row["id"]).is_none()
        || row["type"] != kind
        || row["media"]["tmdbId"] != target.external_id
        || row["is4k"].as_bool().is_none()
    {
        return false;
    }
    match &item.input.seasons {
        None => kind == "movie",
        Some(expected) => {
            let Some(seasons) = row["seasons"].as_array() else {
                return false;
            };
            let mut observed: Vec<_> = seasons
                .iter()
                .filter_map(|season| positive_id(&season["seasonNumber"]))
                .collect();
            observed.sort_unstable();
            observed.len() == seasons.len() && &observed == expected
        }
    }
}

async fn inspect_seerr(client: &ArrClient<'_>, item: &Proposal) -> Result<Observation, ApiError> {
    let Some(id) = item.execution_request_id else {
        // Inspect only the bounded current request page, never attribute a receipt.
        let page: Value = client
            .get_json_with_query("/api/v1/request", &[("take", 50), ("skip", 0)], ERRORS)
            .await?;
        return Ok(request_page(item, &page));
    };
    let row: Value = client
        .get_json(&format!("/api/v1/request/{id}"), ERRORS)
        .await?;
    Ok(if row["id"] == id && seerr_request(item, &row) {
        Observation::Observed
    } else {
        Observation::Ambiguous
    })
}

fn request_page(item: &Proposal, data: &Value) -> Observation {
    let Some(rows) = data["results"].as_array().filter(|rows| rows.len() <= 50) else {
        return Observation::Unverified;
    };
    let mut ids = std::collections::HashSet::new();
    let mut matches = 0;
    for row in rows {
        let Some(id) = positive_id(&row["id"]) else {
            return Observation::Unverified;
        };
        if !ids.insert(id) {
            return Observation::Ambiguous;
        }
        if seerr_request(item, row) {
            matches += 1;
        }
    }
    match matches {
        0 => Observation::Unverified,
        1 => Observation::Observed,
        _ => Observation::Ambiguous,
    }
}

fn queue(
    data: &Value,
    url: &str,
    reference: &str,
    movie: Option<u64>,
    episode: Option<(u64, u64)>,
) -> Observation {
    let Some(rows) = data["records"].as_array() else {
        return Observation::Unverified;
    };
    let count = rows
        .iter()
        .filter(|row| {
            let target = match (movie, episode) {
                (Some(id), None) => row["movieId"] == id,
                (None, Some((series, ep))) => row["seriesId"] == series && row["episodeId"] == ep,
                _ => false,
            };
            target
                && row["downloadId"].as_str().is_some_and(|id| {
                    crate::manual_grab::transfer_ref(url, id, movie, episode).as_deref()
                        == Some(reference)
                })
        })
        .count();
    match count {
        0 => Observation::NotObserved,
        1 => Observation::Observed,
        _ => Observation::Ambiguous,
    }
}

fn import_history(
    data: &Value,
    url: &str,
    reference: &str,
    movie: Option<u64>,
    episode: Option<(u64, u64)>,
) -> Observation {
    let Some(rows) = data["records"].as_array().filter(|rows| rows.len() <= 100) else {
        return Observation::Unverified;
    };
    let mut ids = std::collections::HashSet::new();
    let mut imports = Vec::new();
    for row in rows {
        let Some(id) = positive_id(&row["id"]) else {
            return Observation::Unverified;
        };
        if !ids.insert(id) {
            return Observation::Ambiguous;
        }
        let imported = match (movie, episode) {
            (Some(_), None) => matches!(
                row["eventType"].as_str(),
                Some("movieFolderImported" | "downloadFolderImported")
            ),
            (None, Some(_)) => row["eventType"] == "downloadFolderImported",
            _ => false,
        };
        if imported {
            imports.push(row.clone());
        }
    }
    match queue(&json!({"records":imports}), url, reference, movie, episode) {
        Observation::Observed => Observation::ImportObserved,
        other => other,
    }
}

async fn inspect_release(
    client: &ArrClient<'_>,
    url: &str,
    item: &Proposal,
) -> Result<Observation, ApiError> {
    let Some(reference) = item
        .release_attempt
        .as_ref()
        .and_then(|attempt| attempt.transfer_ref.as_deref())
    else {
        return Ok(Observation::Unverified);
    };
    let (movie, episode) = match &item.input.release {
        Some(Selection::Radarr { movie_id, .. }) => (Some(*movie_id), None),
        Some(Selection::Sonarr {
            series_id,
            episode_id,
            ..
        }) => (None, Some((*series_id, *episode_id))),
        None => return Ok(Observation::Unverified),
    };
    let data: Value = client
        .get_json("/api/v3/queue?page=1&pageSize=100", ERRORS)
        .await?;
    let queued = queue(&data, url, reference, movie, episode);
    if queued != Observation::NotObserved {
        return Ok(queued);
    }
    // A transfer can leave the queue after import. Only an exact transfer and
    // media match in the retained history is evidence; absence proves nothing.
    let history: Value = client
        .get_json_with_text_query(
            "/api/v3/history",
            &[
                ("page", "1"),
                ("pageSize", "100"),
                ("sortKey", "id"),
                ("sortDirection", "descending"),
            ],
            ERRORS,
        )
        .await?;
    Ok(import_history(&history, url, reference, movie, episode))
}

async fn observe(
    client: &ArrClient<'_>,
    url: &str,
    item: &Proposal,
) -> Result<Observation, ApiError> {
    if item.input.release.is_some() {
        return inspect_release(client, url, item).await;
    }
    if item.input.kind == ProposalKind::SeerrRequest {
        return inspect_seerr(client, item).await;
    }
    let Some(target) = &item.input.target else {
        return Ok(Observation::Unverified);
    };
    let (path, field, identity) = match item.input.kind {
        ProposalKind::FilmAdd if target.source == "tmdb" && target.external_id > 0 => {
            ("/api/v3/movie", "tmdbId", json!(target.external_id))
        }
        ProposalKind::SeriesAdd if target.source == "tvdb" && target.external_id > 0 => {
            ("/api/v3/series", "tvdbId", json!(target.external_id))
        }
        ProposalKind::LidarrArtist => {
            let Some(id) = target.source.strip_prefix("musicbrainz:") else {
                return Ok(Observation::Unverified);
            };
            ("/api/v1/artist", "foreignArtistId", json!(id))
        }
        _ => return Ok(Observation::Unverified),
    };
    let rows: Vec<Value> = client.get_json(path, ERRORS).await?;
    Ok(catalog(&rows, field, &identity, item.execution_request_id))
}

fn conflict() -> ApiError {
    error(StatusCode::CONFLICT, "Opération modifiée ou non exécutée")
}

fn response(item: &Proposal, result: Observation) -> Json<Value> {
    Json(json!({
        "proposalId":item.id,"observation":result,"observedAt":crate::security::session::now(),
        "execution":execution_state(item),"readOnly":true,"executionAllowed":false,
        "retryAllowed":false,"causationVerified":false,"completionVerified":false,
        "historicalInstallationVerified":false,"requestFormatVerified":false
    }))
}

/// Inspects the current configured provider from a trusted administrator session.
pub(crate) async fn inspect(
    State(c): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    inspect_inner(&c, &id, None).await
}

async fn inspect_inner(
    c: &Shared,
    id: &str,
    confirmed: Option<review::Confirmation>,
) -> Result<Json<Value>, ApiError> {
    let item = {
        let _guard = c.gateway.approval_lock.lock().await;
        load(c, crate::security::session::now())
            .await?
            .into_iter()
            .find(|item| item.id == id)
            .filter(|item| {
                item.execution_attempted_at.is_some() || item.execution_request_id.is_some()
            })
            .ok_or_else(conflict)?
    };
    let store = match (&item.input.release, item.input.kind) {
        (Some(Selection::Radarr { .. }), _) | (None, ProposalKind::FilmAdd) => &c.settings,
        (Some(Selection::Sonarr { .. }), _) | (None, ProposalKind::SeriesAdd) => &c.sonarr,
        (None, ProposalKind::LidarrArtist) => &c.lidarr,
        (None, ProposalKind::SeerrRequest) => &c.seerr,
        _ if confirmed.is_none() => return Ok(response(&item, Observation::Unverified)),
        _ => return Err(conflict()),
    };
    let settings = store
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Service non configuré"))?;
    let reference = review::reference(&item, &settings);
    if confirmed
        .as_ref()
        .is_some_and(|input| !input.matches(&reference))
    {
        return Err(conflict());
    }
    let result = tokio::time::timeout(WAIT, async {
        let client = ArrClient::new(&settings, c.network_policy).await?;
        observe(&client, &settings.url, &item).await
    })
    .await
    .map_err(|_| error(StatusCode::GATEWAY_TIMEOUT, "Vérification expirée"))??;
    // Do not display evidence read against a stale configuration or changed attempt.
    let _guard = c.gateway.approval_lock.lock().await;
    let current = store.read().await;
    if current
        .as_ref()
        .is_none_or(|value| value.url != settings.url || value.api_key != settings.api_key)
        || !load(c, crate::security::session::now())
            .await?
            .iter()
            .any(|record| record == &item)
    {
        return Err(conflict());
    }
    let mut output = response(&item, result);
    output.0["reviewRef"] = json!(reference);
    if let Some(input) = confirmed {
        if input.expected != result {
            return Err(conflict());
        }
        output.0["administratorReview"] = review::save(c, &item, result).await?;
    }
    Ok(output)
}

/// Mounts the inbox and observation endpoint on the protected router.
pub(crate) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/approvals", get(list))
        .route(
            "/api/approvals/:id/observe",
            get(inspect).post(review::confirm),
        )
        .merge(portainer_review::routes())
}

#[path = "approval_observation_review.rs"]
pub(super) mod review;

#[cfg(test)]
#[path = "approval_observation_tests.rs"]
mod tests;
