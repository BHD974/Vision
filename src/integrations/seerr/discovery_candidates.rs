use super::*;
use std::collections::{BTreeSet, VecDeque};

pub(super) fn candidate_genres(item: &Value) -> Vec<u64> {
    item["genreIds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .filter(|id| *id > 0)
        .take(16)
        .collect()
}

pub(super) fn candidates(
    items: &[Value],
    movies: &BTreeSet<u64>,
    series: &BTreeSet<u64>,
) -> Vec<Value> {
    // All status rows take precedence over a conflicting available-looking duplicate.
    let blocked: BTreeSet<(String, u64)> = items
        .iter()
        .filter_map(project_result)
        .filter(|item| {
            ["status", "status4k"].iter().any(|field| {
                item.get(field)
                    .and_then(Value::as_u64)
                    .is_some_and(|status| (2..=5).contains(&status))
            })
        })
        .filter_map(|item| Some((item["mediaType"].as_str()?.to_owned(), item["id"].as_u64()?)))
        .collect();
    let mut evidence = std::collections::BTreeMap::new();
    let mut collection_sources = BTreeSet::new();
    for raw in items {
        if let (Some(kind), Some(id), Some(seed)) = (
            raw["mediaType"].as_str(),
            raw["id"].as_u64(),
            raw["discoverySeed"].as_u64(),
        ) {
            if raw["discoverySource"] == "collection" {
                collection_sources.insert((kind, id));
            }
            evidence
                .entry((kind, id))
                .or_insert_with(BTreeSet::new)
                .insert(seed);
        }
    }
    // Combine canonical duplicates before choosing the display row. A trending
    // entry must not erase the provider metadata of an observed recommendation.
    let mut combined = std::collections::BTreeMap::<(String, u64), Value>::new();
    let mut order = Vec::new();
    for raw in items {
        let Some(mut item) = project_result(raw) else {
            continue;
        };
        let (Some(kind), Some(id)) = (item["mediaType"].as_str(), item["id"].as_u64()) else {
            continue;
        };
        let key = (kind.to_owned(), id);
        let known = if kind == "movie" { movies } else { series };
        if known.contains(&id) || blocked.contains(&key) {
            continue;
        }
        let genres = candidate_genres(raw);
        item["genreIds"] = json!(genres);
        item["originCountry"] = json!(raw["originCountry"]);
        item["originalLanguage"] = json!(raw["originalLanguage"]);
        if let Some(credits) = raw.get("credits") {
            item["credits"] = json!(credits);
        }
        if let Some(previous) = combined.get_mut(&key) {
            // Complete missing evidence; never infer country, language or genre
            // from a title, and never replace verified provider metadata with null.
            for field in ["genreIds", "originCountry"] {
                if let Some(incoming) = item[field].as_array() {
                    let target = previous[field].as_array().cloned().unwrap_or_default();
                    let mut merged = target;
                    for value in incoming {
                        if !merged.contains(value) {
                            merged.push(value.clone());
                        }
                    }
                    previous[field] = json!(merged);
                }
            }
            for field in ["originalLanguage", "credits"] {
                let absent = previous[field].is_null()
                    || previous[field].as_array().is_some_and(Vec::is_empty);
                if absent && !item[field].is_null() {
                    previous[field] = item[field].clone();
                }
            }
        } else {
            order.push(key.clone());
            combined.insert(key, item);
        }
    }
    let mut eligible: Vec<Value> = order
        .into_iter()
        .filter_map(|key| {
            let mut item = combined.remove(&key)?;
            if let Some(seed) = evidence
                .get(&(key.0.as_str(), key.1))
                .and_then(|seeds| seeds.first())
                .copied()
            {
                item["discoverySeed"] = json!(seed);
            }
            if collection_sources.contains(&(key.0.as_str(), key.1)) {
                item["discoverySource"] = json!("collection");
            }
            item["availability"] = json!("unknown");
            item["reason"] = json!(if item["discoverySource"] == "collection" {
                "observed_collection"
            } else if item["discoverySeed"].is_number() {
                "observed_media_similarity"
            } else {
                "provider_trending"
            });
            Some(item)
        })
        .collect();
    // Independent observed titles outrank trends within each category. A single
    // observed match remains stronger than popularity without playback evidence.
    eligible.sort_by_key(|item| {
        let kind = item["mediaType"].as_str().unwrap_or_default();
        let id = item["id"].as_u64().unwrap_or_default();
        let observed = item["reason"] == "observed_media_similarity"
            || item["reason"] == "observed_collection";
        (
            !observed,
            std::cmp::Reverse(evidence.get(&(kind, id)).map_or(0, BTreeSet::len)),
        )
    });
    // Keep independently useful film, series and anime suggestions in the bounded set.
    let mut movies: VecDeque<_> = eligible
        .iter()
        .filter(|item| item["mediaType"] == "movie")
        .cloned()
        .collect();
    let mut series: VecDeque<_> = eligible
        .iter()
        .filter(|item| profile::tv_category(item) == "tv")
        .cloned()
        .collect();
    let mut anime: VecDeque<_> = eligible
        .iter()
        .filter(|item| profile::tv_category(item) == "anime")
        .cloned()
        .collect();
    let mut balanced = Vec::new();
    while balanced.len() < MAX_CANDIDATES {
        let mut added = false;
        for category in [&mut movies, &mut series, &mut anime] {
            if let Some(item) = category.pop_front() {
                balanced.push(item);
                added = true;
                if balanced.len() == MAX_CANDIDATES {
                    break;
                }
            }
        }
        if !added {
            break;
        }
    }
    balanced
}
