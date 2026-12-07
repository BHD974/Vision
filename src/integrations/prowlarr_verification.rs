use crate::{
    arr_client::ArrClient,
    error,
    models::VerifyProwlarrRelease,
    prowlarr_protocol,
    release_validation::{grab_identity, release_identity},
    ApiError,
};
use axum::http::StatusCode;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

// Repeated observations from title variants share a key, while distinct
// source records keep their own row even when the display identities match.
pub(super) fn prowlarr_observation_key(release: &Value) -> String {
    json!([
        release["guid"],
        release["indexerId"],
        release["title"],
        release["indexer"],
        release["size"],
        prowlarr_protocol(release.get("protocol")),
        release["infoHash"],
    ])
    .to_string()
}

pub(super) fn record_prowlarr_discovery(
    releases: &mut Vec<Value>,
    seen: &mut HashSet<String>,
    release: Value,
) {
    if grab_identity(&release).is_none() || seen.insert(prowlarr_observation_key(&release)) {
        releases.push(release);
    }
}

#[derive(Default)]
pub(super) struct ProwlarrCounterpartCandidates {
    observations: HashMap<(String, String), HashSet<String>>,
}

impl ProwlarrCounterpartCandidates {
    pub(super) fn record(&mut self, title: &str, release: &Value) {
        if let Some(identity) = release_identity(release).filter(|(_, name)| name == title) {
            self.observations
                .entry(identity)
                .or_default()
                .insert(prowlarr_observation_key(release));
        }
    }

    pub(super) fn contains_conflict(&self, release: &Value) -> bool {
        release_identity(release)
            .and_then(|identity| self.observations.get(&identity))
            .is_some_and(|observations| observations.len() > 1)
    }
}
pub(super) fn has_zero_seed_torrent(release: &Value) -> bool {
    release
        .get("protocol")
        .and_then(Value::as_str)
        .is_some_and(|p| p.eq_ignore_ascii_case("torrent"))
        && release.get("seeders").and_then(Value::as_u64) == Some(0)
}
// A result may repeat across title variants. Any conflicting result for the
// same source identity invalidates the verification, even in a later query.
pub(super) fn record_prowlarr_match(
    verified: &mut Option<Value>,
    releases: &[Value],
    input: &VerifyProwlarrRelease,
) -> Result<(), ()> {
    let mut matches = releases.iter().filter(|release| {
        release.get("guid").and_then(Value::as_str) == Some(input.guid.as_str())
            && release.get("indexerId").and_then(Value::as_i64) == Some(input.indexer_id)
    });
    let Some(found) = matches.next() else {
        return Ok(());
    };
    if matches.next().is_some()
        || found.get("title").and_then(Value::as_str) != Some(input.title.as_str())
        || found.get("size").and_then(Value::as_u64) != Some(input.size)
        || input
            .indexer
            .as_deref()
            .is_some_and(|indexer| found.get("indexer").and_then(Value::as_str) != Some(indexer))
        || (prowlarr_protocol(found.get("protocol")) == Some("torrent")
            && found.get("seeders").and_then(Value::as_u64) == Some(0))
        || verified.as_ref().is_some_and(|previous| {
            previous.get("indexer") != found.get("indexer")
                || previous.get("infoHash").filter(|hash| !hash.is_null())
                    != found.get("infoHash").filter(|hash| !hash.is_null())
                || prowlarr_protocol(previous.get("protocol"))
                    != prowlarr_protocol(found.get("protocol"))
        })
    {
        return Err(());
    }
    if verified.is_none() {
        *verified = Some(found.clone());
    }
    Ok(())
}

pub(super) async fn recheck_prowlarr_release(
    client: &ArrClient<'_>,
    queries: impl Iterator<Item = String>,
    categories: Option<&str>,
    input: &VerifyProwlarrRelease,
) -> Result<Option<(Value, bool)>, ApiError> {
    let mut verified = None;
    let mut candidates = ProwlarrCounterpartCandidates::default();
    let title = input.title.trim().to_ascii_lowercase();
    for query in queries {
        let mut request = client
            .get("/api/v1/search")
            .query(&[("query", query.as_str()), ("type", "search")]);
        if let Some(categories) = categories {
            request = request.query(&[("categories", categories)]);
        }
        let response = request
            .send()
            .await
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Prowlarr inaccessible"))?;
        if !response.status().is_success() {
            return Err(error(StatusCode::BAD_GATEWAY, "Recherche Prowlarr refusée"));
        }
        let releases: Value = response
            .json()
            .await
            .map_err(|_| error(StatusCode::BAD_GATEWAY, "Résultats Prowlarr invalides"))?;
        let entries = releases
            .as_array()
            .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Format Prowlarr inattendu"))?;
        if record_prowlarr_match(&mut verified, entries, input).is_err() {
            return Ok(None);
        }
        for release in entries {
            candidates.record(&title, release);
        }
    }
    Ok(verified.map(|release| {
        let ambiguous = candidates.contains_conflict(&release);
        (release, ambiguous)
    }))
}

#[cfg(test)]
pub(super) fn matching_prowlarr_release(
    releases: &Value,
    guid: &str,
    indexer_id: i64,
    title: &str,
    size: u64,
) -> Option<Value> {
    if guid.trim().is_empty() || indexer_id <= 0 || title.trim().is_empty() || size == 0 {
        return None;
    }
    let input = VerifyProwlarrRelease {
        guid: guid.into(),
        indexer_id,
        title: title.into(),
        size,
        indexer: None,
    };
    let mut verified = None;
    record_prowlarr_match(&mut verified, releases.as_array()?, &input).ok()?;
    verified
}
