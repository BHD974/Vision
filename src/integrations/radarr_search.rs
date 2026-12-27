use crate::{
    arr_client::{ArrClient, ReadErrors},
    error,
    models::Shared,
    prowlarr_verification::has_zero_seed_torrent,
    release_validation::{
        grab_identity_counts, radarr_grab_allowed, radarr_movie_identity_matches, release_identity,
    },
    ApiError,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};

pub(super) fn radarr_release_matches_movie(release: &Value, movie_id: u64) -> bool {
    match release.get("movieId") {
        None => true,
        Some(id) => id.as_u64() == Some(movie_id),
    }
}
/// Summarizes movie association fields without exposing release identifiers.
pub(super) fn movie_id_coverage(releases: &[Value], requested: u64) -> Value {
    let mut matching = 0usize;
    let mut missing = 0usize;
    let mut mismatched = 0usize;
    let mut invalid = 0usize;
    for release in releases {
        match release.get("movieId") {
            None => missing += 1,
            Some(value) if value.as_u64() == Some(requested) => matching += 1,
            Some(value) if value.as_u64().is_some() => mismatched += 1,
            Some(_) => invalid += 1,
        }
    }
    json!({
        "matching": matching,
        "missing": missing,
        "mismatched": mismatched,
        "invalid": invalid
    })
}
pub(super) fn matching_radarr_counterpart<'a>(
    radarr: &'a Value,
    prowlarr: &Value,
    movie_id: u64,
) -> Option<&'a Value> {
    let identity = release_identity(prowlarr)?;
    let mut matches = radarr
        .as_array()?
        .iter()
        .filter(|release| release_identity(release).as_ref() == Some(&identity));
    let found = matches.next()?;
    if matches.next().is_some()
        || !radarr_release_matches_movie(found, movie_id)
        || has_zero_seed_torrent(found)
        || !found
            .get("guid")
            .and_then(Value::as_str)
            .is_some_and(|guid| !guid.trim().is_empty() && guid.len() <= 1024)
        || !found
            .get("indexerId")
            .and_then(Value::as_i64)
            .is_some_and(|id| id > 0)
    {
        return None;
    }
    // Radarr grab revalidates GUID + indexerId. Reject counterpart identities
    // that would be ambiguous in the full interactive Radarr catalog.
    let guid = found.get("guid").and_then(Value::as_str)?;
    let indexer_id = found.get("indexerId").and_then(Value::as_i64)?;
    if radarr
        .as_array()?
        .iter()
        .filter(|release| {
            release.get("guid").and_then(Value::as_str) == Some(guid)
                && release.get("indexerId").and_then(Value::as_i64) == Some(indexer_id)
        })
        .count()
        != 1
    {
        return None;
    }
    Some(found)
}
// Read-only interactive release search. Selecting a release never triggers a download.
pub(super) async fn radarr_releases(
    Path(movie_id): Path<u64>,
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    if movie_id == 0 {
        return Err(error(StatusCode::BAD_REQUEST, "Film invalide"));
    }
    let settings = c
        .settings
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Radarr non configuré"))?;
    let client = ArrClient::new(&settings, c.network_policy).await?;
    // Verify the requested movie belongs to this Radarr instance.
    let movie: Value = client
        .get_json_with_status(
            &format!("/api/v3/movie/{movie_id}"),
            ReadErrors {
                transport: "Radarr inaccessible",
                status: "Film introuvable dans Radarr",
                json: "Film Radarr invalide",
            },
            StatusCode::NOT_FOUND,
        )
        .await?;
    if !radarr_movie_identity_matches(&movie, movie_id) {
        return Err(error(
            StatusCode::CONFLICT,
            "Identité du film Radarr incohérente",
        ));
    }
    let value: Value = client
        .get_json_with_query(
            "/api/v3/release",
            &[("movieId", movie_id)],
            ReadErrors {
                transport: "Recherche Radarr indisponible",
                status: "Recherche interactive refusée par Radarr",
                json: "Résultats de recherche invalides",
            },
        )
        .await?;
    let entries = value
        .as_array()
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Format des résultats inattendu"))?;
    let movie_id_coverage = movie_id_coverage(entries, movie_id);
    // Keep the best candidates inside the 150-result display cap.
    // Preserve Radarr's original ordering within each priority group.
    let identity_counts = grab_identity_counts(entries);
    let mut prioritized: Vec<_> = entries
        .iter()
        .map(|release| {
            (
                release,
                radarr_grab_allowed(&identity_counts, release, movie_id),
            )
        })
        .collect();
    prioritized.sort_by_key(|(release, can_grab)| {
        let accepted = release.get("rejected").and_then(Value::as_bool) == Some(false);
        (has_zero_seed_torrent(release), !can_grab, !accepted)
    });
    let safe: Vec<Value> = prioritized.into_iter().take(150).map(|(r, grab_available)| {
        json!({
        "delegationIdentityMatches":crate::release_validation::identity::matches(r,movie_id,0),
        "comparisonEligible":crate::release_validation::unique_candidate(&identity_counts,r)
            && radarr_release_matches_movie(r,movie_id) && !has_zero_seed_torrent(r),
        "grabAvailable":grab_available,"releaseIdentity":release_identity(r),
        "title":r.get("title"),"quality":r.pointer("/quality/quality/name"),"size":r.get("size"),
        "guid":r.get("guid"),"indexerId":r.get("indexerId"),
        "indexer":r.get("indexer"),"seeders":r.get("seeders"),"peers":r.get("peers"),
        "languages":r.get("languages"),"rejected":r.get("rejected"),"rejections":r.get("rejections"),
        "customFormatScore":r.get("customFormatScore"),"protocol":r.get("protocol")
    })}).collect();
    Ok(Json(
        json!({"movieId":movie_id,"movieIdCoverage":movie_id_coverage,"count":safe.len(),"total":entries.len(),"truncated":entries.len()>150,"releases":safe,"readOnly":true}),
    ))
}
