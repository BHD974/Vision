#[path = "gateway/approval_grab_identity.rs"]
pub(crate) mod identity;

use crate::{
    prowlarr_verification::has_zero_seed_torrent, radarr_search::radarr_release_matches_movie,
};
#[cfg(test)]
use serde_json::json;
use serde_json::Value;
#[cfg(test)]
use std::collections::HashMap;

// Display and counterpart matching use the complete title and indexer name.
pub(super) fn release_identity(release: &Value) -> Option<(String, String)> {
    let indexer = release
        .get("indexer")
        .and_then(Value::as_str)?
        .trim()
        .to_ascii_lowercase();
    let title = release
        .get("title")
        .and_then(Value::as_str)?
        .trim()
        .to_ascii_lowercase();
    if indexer.is_empty() || title.is_empty() {
        return None;
    }
    Some((indexer, title))
}
// Missing or malformed season metadata must never silently bypass the
// stricter association rules required for specials (season zero).
pub(super) fn episode_requires_explicit_association(episode: &Value) -> bool {
    episode
        .get("seasonNumber")
        .and_then(Value::as_u64)
        .is_none_or(|season| season == 0)
}
pub(super) fn sonarr_release_matches_episode(
    release: &Value,
    series_id: u64,
    episode_id: u64,
    require_explicit: bool,
) -> bool {
    if release
        .get("seriesId")
        .and_then(Value::as_u64)
        .is_some_and(|id| id != series_id)
        || release
            .get("episodeId")
            .and_then(Value::as_u64)
            .is_some_and(|id| id != episode_id)
    {
        return false;
    }
    let episode_ids = release.get("episodeIds").and_then(Value::as_array);
    if episode_ids.is_some_and(|ids| !ids.iter().any(|id| id.as_u64() == Some(episode_id))) {
        return false;
    }
    // Conflicting or malformed association fields are never trustworthy,
    // even when another field happens to contain the requested episode.
    if release.get("seriesId").is_some()
        && release.get("seriesId").and_then(Value::as_u64).is_none()
        || release.get("episodeId").is_some()
            && release.get("episodeId").and_then(Value::as_u64).is_none()
        || release.get("episodeIds").is_some() && episode_ids.is_none()
        || episode_ids.is_some_and(|ids| ids.iter().any(|id| id.as_u64().is_none()))
    {
        return false;
    }
    !require_explicit
        || release.get("episodeId").and_then(Value::as_u64) == Some(episode_id)
        || episode_ids.is_some_and(|ids| ids.iter().any(|id| id.as_u64() == Some(episode_id)))
}
pub(super) fn sonarr_grab_allowed(
    releases: &Value,
    release: &Value,
    series_id: u64,
    episode_id: u64,
    is_special: bool,
) -> bool {
    let Some(guid) = release.get("guid").and_then(Value::as_str) else {
        return false;
    };
    let Some(indexer_id) = release.get("indexerId").and_then(Value::as_i64) else {
        return false;
    };
    !guid.trim().is_empty()
        && guid.len() <= 1024
        && indexer_id > 0
        && matching_allowed_release(releases, guid, indexer_id).is_some()
        && sonarr_release_matches_episode(release, series_id, episode_id, is_special)
}
pub(super) fn unique_sonarr_counterpart<'a>(
    releases: &'a [Value],
    candidate: &Value,
    series_id: u64,
    episode_id: u64,
) -> Option<&'a Value> {
    let identity = release_identity(candidate)?;
    let mut matches = releases
        .iter()
        .filter(|release| release_identity(release).as_ref() == Some(&identity));
    let found = matches.next()?;
    if matches.next().is_some()
        || !sonarr_release_matches_episode(found, series_id, episode_id, true)
        || has_zero_seed_torrent(found)
        || blocks_grab(found)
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
    // A matching title/indexer is not sufficient if Sonarr's own grab
    // identity (GUID + indexerId) is duplicated elsewhere in the catalog.
    let guid = found.get("guid").and_then(Value::as_str)?;
    let indexer_id = found.get("indexerId").and_then(Value::as_i64)?;
    if releases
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
#[cfg(test)]
pub(super) fn annotate_special_counterparts(
    releases: &mut [Value],
    sonarr_entries: Option<&[Value]>,
    series_id: u64,
    episode_id: u64,
) {
    let mut counts = HashMap::new();
    for identity in releases.iter().filter_map(release_identity) {
        *counts.entry(identity).or_insert(0) += 1;
    }
    let source_counts = grab_identity_counts(releases);
    let ambiguous_rows: Vec<bool> = releases
        .iter()
        .map(|release| {
            release_identity(release)
                .and_then(|identity| counts.get(&identity))
                .is_some_and(|count| *count > 1)
                || grab_identity(release)
                    .and_then(|identity| source_counts.get(&identity))
                    .is_some_and(|count| *count > 1)
        })
        .collect();
    for (candidate, ambiguous) in releases.iter_mut().zip(ambiguous_rows) {
        let counterpart = sonarr_entries.filter(|_| !ambiguous).and_then(|entries| {
            unique_sonarr_counterpart(entries, candidate, series_id, episode_id)
        });
        if let Some(object) = candidate.as_object_mut() {
            object.insert("prowlarrCounterpartAmbiguous".into(), json!(ambiguous));
            object.insert(
                "sonarrCounterpartAvailable".into(),
                json!(counterpart.is_some()),
            );
            if let Some(found) = counterpart {
                object.insert("sonarrGuid".into(), found["guid"].clone());
                object.insert("sonarrTitle".into(), found["title"].clone());
                object.insert("sonarrIndexer".into(), found["indexer"].clone());
                object.insert(
                    "sonarrIndexerId".into(),
                    found.get("indexerId").cloned().unwrap_or(Value::Null),
                );
            }
        }
    }
}
pub(super) fn radarr_movie_identity_matches(movie: &Value, movie_id: u64) -> bool {
    movie_id > 0 && movie.get("id").and_then(Value::as_u64) == Some(movie_id)
}
pub(super) fn grab_identity(release: &Value) -> Option<(&str, i64)> {
    let guid = release.get("guid").and_then(Value::as_str)?;
    let indexer_id = release.get("indexerId").and_then(Value::as_i64)?;
    if guid.trim().is_empty() || guid.len() > 1024 || indexer_id <= 0 {
        return None;
    }
    Some((guid, indexer_id))
}

pub(super) fn grab_identity_counts(
    releases: &[Value],
) -> std::collections::HashMap<(&str, i64), usize> {
    let mut counts = std::collections::HashMap::new();
    for identity in releases.iter().filter_map(grab_identity) {
        *counts.entry(identity).or_insert(0) += 1;
    }
    counts
}

fn blocks_grab(found: &Value) -> bool {
    found.get("rejected").is_some_and(|flag| flag != false)
        || found
            .get("rejections")
            .is_some_and(|list| !list.as_array().is_some_and(Vec::is_empty))
        || found
            .get("downloadAllowed")
            .is_some_and(|flag| flag != true)
}

/// Requires a unique upstream identity even for a rejected comparison candidate.
pub(super) fn unique_candidate(
    counts: &std::collections::HashMap<(&str, i64), usize>,
    row: &Value,
) -> bool {
    grab_identity(row).is_some_and(|identity| counts.get(&identity) == Some(&1))
}

pub(super) fn radarr_grab_allowed(
    identity_counts: &std::collections::HashMap<(&str, i64), usize>,
    release: &Value,
    movie_id: u64,
) -> bool {
    unique_candidate(identity_counts, release)
        && !has_zero_seed_torrent(release)
        && !blocks_grab(release)
        && radarr_release_matches_movie(release, movie_id)
}
pub(super) fn matching_allowed_release<'a>(
    releases: &'a Value,
    guid: &str,
    indexer_id: i64,
) -> Option<&'a Value> {
    // Refuse ambiguous identities rather than silently grabbing the first match.
    let mut matches = releases
        .as_array()?
        .iter()
        .filter(|release| grab_identity(release) == Some((guid, indexer_id)));
    let found = matches.next()?;
    if matches.next().is_some() || has_zero_seed_torrent(found) || blocks_grab(found) {
        return None;
    }
    Some(found)
}

/// Selects a unique freshly discovered release, enforcing identity and UI selection rules.
pub(super) fn verified_grab_release<'a>(
    releases: &'a Value,
    input: &crate::models::GrabRelease,
    belongs_to_item: impl Fn(&Value) -> bool,
    counterpart_exists: impl Fn(&Value) -> bool,
) -> Option<&'a Value> {
    matching_allowed_release(releases, &input.guid, input.indexer_id)
        .filter(|release| belongs_to_item(release))
        .filter(|release| {
            input.selection.as_ref().is_none_or(|selection| {
                selection.matches(release)
                    && (!selection.counterpart || counterpart_exists(release))
            })
        })
}

#[cfg(test)]
mod verified_grab_tests {
    use super::*;
    use crate::models::{GrabRelease, ReleaseSelection};

    fn request(counterpart: bool) -> GrabRelease {
        GrabRelease {
            guid: "id-1".into(),
            indexer_id: 4,
            confirm: true,
            selection: Some(ReleaseSelection {
                title: Some("Exact release".into()),
                indexer: Some("Indexer".into()),
                counterpart,
            }),
        }
    }

    #[test]
    fn fresh_rejections_block_even_a_matching_identity() {
        for reason in [
            json!({"rejected":true}),
            json!({"rejected":false,"rejections":["quality"]}),
            json!({"rejections":null}),
            json!({"downloadAllowed":false}),
        ] {
            let mut row = json!({"guid":"id-1","indexerId":4});
            for (key, value) in reason.as_object().unwrap() {
                row[key] = value.clone();
            }
            assert!(matching_allowed_release(&json!([row]), "id-1", 4).is_none());
        }
    }

    #[test]
    fn selected_release_requires_exact_identity_and_metadata() {
        let releases = json!([
            {"guid":"id-1","indexerId":4,"title":"Exact release","indexer":"Indexer"},
            {"guid":"id-2","indexerId":4,"title":"Different release","indexer":"Indexer"}
        ]);
        let request = request(false);
        let found = verified_grab_release(&releases, &request, |_| true, |_| false);
        assert_eq!(found.and_then(|v| v["guid"].as_str()), Some("id-1"));
        assert!(verified_grab_release(&releases, &request, |_| false, |_| true).is_none());
    }

    #[test]
    fn selected_counterpart_must_be_freshly_verified() {
        let releases = json!([
            {"guid":"id-1","indexerId":4,"title":"Exact release","indexer":"Indexer"}
        ]);
        let request = request(true);
        assert!(verified_grab_release(&releases, &request, |_| true, |_| false).is_none());
        assert!(verified_grab_release(&releases, &request, |_| true, |_| true).is_some());
    }

    #[test]
    fn duplicate_grab_identity_is_rejected() {
        let releases = json!([
            {"guid":"id-1","indexerId":4,"title":"Exact release","indexer":"Indexer"},
            {"guid":"id-1","indexerId":4,"title":"Exact release","indexer":"Indexer"}
        ]);
        assert!(verified_grab_release(&releases, &request(false), |_| true, |_| true).is_none());
    }
}
