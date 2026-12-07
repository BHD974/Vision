use super::*;
use std::collections::{BTreeMap, BTreeSet};

type Evidence = BTreeMap<(String, u64), usize>;

fn record(evidence: &mut Evidence, kind: &str, id: u64, detail: &Value) {
    if detail["id"].as_u64() != Some(id) {
        return;
    }
    let ids: BTreeSet<_> = detail["genres"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|genre| genre["id"].as_u64())
        .filter(|id| *id > 0)
        .take(16)
        .collect();
    for id in ids {
        *evidence.entry((kind.to_owned(), id)).or_default() += 1;
    }
}

/// Reads genre evidence only from distinct, canonical observed titles.
pub(super) async fn observed_genres(
    client: &ArrClient<'_>,
    seeds: &[(&str, u64)],
) -> (Evidence, Vec<Value>, Vec<(String, u64, Value)>) {
    let mut collections = Vec::new();
    let mut details = Vec::new();
    let mut collection_ids = BTreeSet::new();
    let mut evidence = Evidence::new();
    let mut seen = BTreeSet::new();
    // Bound the entire read-only evidence stage, including collection details.
    // Preserve successfully collected evidence on deadline expiration.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    for &(kind, id) in seeds.iter().take(MAX_SIMILAR_SEEDS) {
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        if !seen.insert((kind, id)) {
            continue;
        }
        let path = format!("/api/v1/{kind}/{id}");
        let response = tokio::time::timeout_at(
            deadline.min(tokio::time::Instant::now() + std::time::Duration::from_secs(2)),
            client.get_json::<Value>(&path, ERRORS),
        )
        .await;
        if let Ok(Ok(detail)) = response {
            record(&mut evidence, kind, id, &detail);
            if detail["id"].as_u64() == Some(id) {
                details.push((kind.to_owned(), id, detail.clone()));
            }
            if kind != "movie" || detail["id"].as_u64() != Some(id) {
                continue;
            }
            let Some(collection_id) = detail.pointer("/collection/id").and_then(Value::as_u64)
            else {
                continue;
            };
            if collection_id == 0
                || collection_ids.len() >= 3
                || !collection_ids.insert(collection_id)
            {
                continue;
            }
            let path = format!("/api/v1/collection/{collection_id}");
            let response = tokio::time::timeout_at(
                deadline.min(tokio::time::Instant::now() + std::time::Duration::from_secs(2)),
                client.get_json::<Value>(&path, ERRORS),
            )
            .await;
            if let Ok(Ok(collection)) = response {
                if collection["id"].as_u64() != Some(collection_id) {
                    continue;
                }
                if let Some(parts) = collection["parts"].as_array() {
                    for mut part in parts.iter().take(20).cloned() {
                        if let Some(object) = part.as_object_mut() {
                            object.insert("mediaType".into(), json!("movie"));
                            object.insert("discoverySeed".into(), json!(id));
                            object.insert("discoverySource".into(), json!("collection"));
                            collections.push(part);
                        }
                    }
                }
            }
        }
    }
    (evidence, collections, details)
}

fn score(item: &Value, evidence: &Evidence) -> usize {
    let Some(kind) = item["mediaType"].as_str() else {
        return 0;
    };
    candidate_genres(item)
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|id| evidence.get(&(kind.to_owned(), id)))
        .copied()
        .filter(|count| *count >= 2)
        .sum()
}

/// Boosts genre overlap supported by at least two distinct observed titles.
pub(super) fn rank_genres(items: &mut [Value], evidence: &Evidence) {
    for item in items.iter_mut() {
        if item["reason"] != "observed_media_similarity"
            && item["reason"] != "observed_collection"
            && score(item, evidence) >= 2
        {
            item["reason"] = json!("observed_genre_overlap");
        }
    }
    items.sort_by_key(|item| {
        let priority = match item["reason"].as_str() {
            Some("observed_media_similarity") => 0,
            Some("observed_collection") => 1,
            Some("observed_genre_overlap") => 2,
            Some("server_format_signal") => 3,
            _ => 4,
        };
        (priority, std::cmp::Reverse(score(item, evidence)))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiple_supported_genres_rank_above_single_overlap() {
        let evidence = Evidence::from([(("movie".into(), 28), 2), (("movie".into(), 12), 2)]);
        let mut items = [
            json!({"mediaType":"movie","genreIds":[28],"reason":"provider_trending"}),
            json!({"mediaType":"movie","genreIds":[28,12],"reason":"provider_trending"}),
        ];
        rank_genres(&mut items, &evidence);
        assert_eq!(items[0]["genreIds"], json!([28, 12]));
    }

    #[test]
    fn genre_evidence_requires_distinct_titles_and_matching_format() {
        let mut evidence = Evidence::new();
        record(
            &mut evidence,
            "movie",
            1,
            &json!({"id":1,"genres":[{"id":28},{"id":28}]}),
        );
        record(
            &mut evidence,
            "movie",
            2,
            &json!({"id":2,"genres":[{"id":28}]}),
        );
        record(
            &mut evidence,
            "tv",
            3,
            &json!({"id":4,"genres":[{"id":28}]}),
        );
        let mut items = [
            json!({"mediaType":"tv","genreIds":[28],"reason":"provider_trending"}),
            json!({"mediaType":"movie","genreIds":[28],"reason":"provider_trending"}),
        ];
        rank_genres(&mut items, &evidence);
        assert_eq!(items[0]["reason"], "observed_genre_overlap");
        assert_eq!(items[1]["reason"], "provider_trending");
    }
}
