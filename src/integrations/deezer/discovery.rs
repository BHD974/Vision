use super::*;
use crate::arr_client::{ArrClient, ReadErrors};
use std::collections::HashSet;

const ERRORS: ReadErrors = ReadErrors {
    transport: "Lidarr inaccessible",
    status: "Lidarr a refusé la connexion",
    json: "Réponse Lidarr invalide",
};
const MAX_SEEDS: usize = 5;
const MAX_SUGGESTIONS: usize = 24;
const MAX_LOOKUPS: usize = 16;

fn artist_id(item: &Value) -> Option<String> {
    crate::domain::music_rank::normalized_id(item.get("foreignArtistId")?.as_str()?)
}

fn name(item: &Value) -> Option<&str> {
    item.get("artistName").and_then(Value::as_str)
}

fn seed_match<'a>(items: &'a [Value], searched: &str) -> Option<&'a Value> {
    let mut matches = items.iter().filter(|item| {
        name(item).is_some_and(|label| label.trim().eq_ignore_ascii_case(searched.trim()))
            && item["deezerId"].as_u64().is_some_and(|id| id > 0)
    });
    let first = matches.next()?;
    matches
        .all(|item| item["deezerId"] == first["deezerId"])
        .then_some(first)
}

fn seed_identity_matches(candidate: &Value, artists: &[Value], seed: &str) -> bool {
    let Some(id) = artist_id(candidate) else {
        return false;
    };
    let ids: HashSet<_> = artists
        .iter()
        .filter(|item| {
            name(item).is_some_and(|label| label.trim().eq_ignore_ascii_case(seed.trim()))
        })
        .filter_map(artist_id)
        .collect();
    ids.len() == 1 && ids.contains(&id)
}

fn spread_seeds(artists: &[String]) -> Vec<String> {
    let mut pool = artists.to_vec();
    pool.sort_by_key(|artist| artist.to_lowercase());
    pool.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    let count = pool.len().min(MAX_SEEDS);
    if count == 0 {
        return Vec::new();
    }
    (0..count)
        .map(|index| pool[index * pool.len() / count].clone())
        .collect()
}

fn choose_related(groups: Vec<Vec<Value>>, excluded_names: &HashSet<String>) -> Vec<Value> {
    let mut groups = groups;
    for group in &mut groups {
        group.sort_by(|a, b| {
            b["fanCount"]
                .as_u64()
                .unwrap_or(0)
                .cmp(&a["fanCount"].as_u64().unwrap_or(0))
        });
    }
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for index in 0..MAX_RESULTS {
        for group in &groups {
            let Some(item) = group.get(index) else {
                continue;
            };
            let Some(label) = name(item) else { continue };
            let Some(id) = item.get("deezerId").and_then(Value::as_u64) else {
                continue;
            };
            if excluded_names.contains(&label.to_lowercase()) || !seen.insert(id) {
                continue;
            }
            result.push(item.clone());
            if result.len() >= MAX_LOOKUPS {
                return result;
            }
        }
    }
    result
}

async fn resolve(
    state: &Shared,
    settings: &crate::models::RadarrSettings,
    candidates: Vec<Value>,
    excluded_ids: &HashSet<String>,
) -> Vec<Value> {
    let mut candidates = candidates;
    crate::app::lidarr::resolve_candidates(state, settings, &mut candidates).await;
    let mut ids = excluded_ids.clone();
    candidates
        .into_iter()
        .filter_map(|mut item| {
            let id = artist_id(&item)?;
            if !ids.insert(id) {
                return None;
            }
            item["reason"] = json!("deezer_similar_artist");
            item["requiresCanonicalValidation"] = json!(false);
            Some(item)
        })
        .take(MAX_SUGGESTIONS)
        .collect()
}

/// Recommends related artists using verified Lidarr library seeds.
///
/// Provider IDs are never used as Lidarr IDs; every result needs a unique exact
/// name match in Lidarr's MusicBrainz-backed artist lookup before being displayed.
pub(crate) async fn music_discovery(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    if !c.deezer.read().await.enabled {
        return Err(error(StatusCode::SERVICE_UNAVAILABLE, "Deezer désactivé"));
    }
    let settings = c
        .lidarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Lidarr non configuré"))?;
    let client = ArrClient::new(&settings, c.network_policy).await?;
    let artists: Vec<Value> = client.get_json("/api/v1/artist", ERRORS).await?;
    let existing_ids: HashSet<_> = artists.iter().filter_map(artist_id).collect();
    let existing_names: HashSet<_> = artists
        .iter()
        .filter_map(name)
        .map(str::to_lowercase)
        .collect();
    let pool = artists
        .iter()
        .filter(|item| artist_id(item).is_some())
        .filter_map(name)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let seeds = spread_seeds(&pool);
    if seeds.is_empty() {
        return Ok(Json(json!({
            "source":"deezer","results":[],"seeds":[],
            "catalogCoverage":true,"readOnly":true
        })));
    }
    let mut groups = Vec::new();
    let mut successful_seeds = 0;
    for seed in &seeds {
        let found = match search(&c, seed, SearchKind::Artist).await {
            Ok(items) => items,
            Err(_) => continue,
        };
        let Some(found) = seed_match(&found, seed) else {
            continue;
        };
        let mut verified = [found.clone()];
        crate::app::lidarr::resolve_candidates(&c, &settings, &mut verified).await;
        if !seed_identity_matches(&verified[0], &artists, seed) {
            continue;
        }
        let Some(id) = found.get("deezerId").and_then(Value::as_u64) else {
            continue;
        };
        if let Ok(items) = related(&c, id).await {
            successful_seeds += 1;
            groups.push(
                items
                    .into_iter()
                    .map(|mut item| {
                        item["discoverySeedName"] = json!(seed);
                        item
                    })
                    .collect(),
            );
        }
    }
    if successful_seeds == 0 {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Deezer : aucune recommandation accessible",
        ));
    }
    let candidates = choose_related(groups, &existing_names);
    let results = resolve(&c, &settings, candidates, &existing_ids).await;
    Ok(Json(json!({
        "source":"deezer","seeds":seeds,"results":results,
        "catalogCoverage":true,"successfulSeeds":successful_seeds,
        "readOnly":true
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn related_candidates_exclude_existing_and_deduplicate() {
        let a = json!({"artistName":"Owned","deezerId":2,"fanCount":200});
        let b = json!({"artistName":"Fresh","deezerId":3,"fanCount":100});
        let c = json!({"artistName":"Rare","deezerId":4,"fanCount":10});
        let items = choose_related(
            vec![vec![a, b.clone()], vec![b.clone(), c]],
            &HashSet::from(["owned".to_owned()]),
        );
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["artistName"], "Fresh");
    }
    #[test]
    fn seed_selection_handles_empty_and_few_artists() {
        let empty: Vec<String> = Vec::new();
        assert!(spread_seeds(&empty).is_empty());
        assert_eq!(
            spread_seeds(&["B".to_owned(), "A".to_owned()]),
            vec!["A", "B"]
        );
    }

    #[test]
    fn seed_identity_rejects_mismatches_and_homonyms() {
        let id = "12345678-1234-1234-1234-123456789abc";
        let other = "12345678-1234-1234-1234-123456789abd";
        let owned = json!({"artistName":"Same","foreignArtistId":id});
        let wrong = json!({"artistName":"Same","foreignArtistId":other});
        assert!(seed_identity_matches(
            &owned,
            std::slice::from_ref(&owned),
            "Same"
        ));
        assert!(!seed_identity_matches(
            &wrong,
            std::slice::from_ref(&owned),
            "Same"
        ));
        assert!(!seed_identity_matches(
            &owned,
            &[owned.clone(), wrong],
            "Same"
        ));
        assert!(!seed_identity_matches(&json!({}), &[owned], "Same"));
    }

    #[test]
    fn seeded_artist_must_match_exactly() {
        let candidates = vec![
            json!({"artistName":"Jackson Five","deezerId":1}),
            json!({"artistName":"Michael Jackson","deezerId":259}),
        ];
        assert_eq!(
            seed_match(&candidates, "Michael Jackson").unwrap()["deezerId"],
            259
        );
        assert!(seed_match(&candidates, "Jackson").is_none());
        let ambiguous = vec![
            json!({"artistName":"Same","deezerId":1}),
            json!({"artistName":"Same","deezerId":2}),
        ];
        assert!(seed_match(&ambiguous, "Same").is_none());
    }
}
