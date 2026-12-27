use super::*;
use std::collections::{BTreeMap, BTreeSet};

type Evidence = BTreeMap<(String, &'static str, u64), usize>;

fn credits(value: &Value, role: &'static str) -> BTreeSet<u64> {
    let path = if role == "cast" {
        "/credits/cast"
    } else {
        "/credits/crew"
    };
    value
        .pointer(path)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|person| role == "cast" || person["job"] == "Director")
        .filter_map(|person| person["id"].as_u64().filter(|id| *id > 0))
        .take(8)
        .collect()
}

fn record(evidence: &mut Evidence, kind: &str, id: u64, detail: &Value) {
    if detail["id"].as_u64() != Some(id) {
        return;
    }
    for role in ["cast", "director"] {
        for person in credits(detail, role) {
            *evidence.entry((kind.to_owned(), role, person)).or_default() += 1;
        }
    }
}

pub(super) fn observe(details: &[(String, u64, Value)]) -> Evidence {
    let mut evidence = Evidence::new();
    let mut seen = BTreeSet::new();
    for (kind, id, detail) in details {
        if seen.insert((kind.as_str(), *id)) {
            record(&mut evidence, kind, *id, detail);
        }
    }
    evidence
}

fn score(item: &Value, evidence: &Evidence) -> usize {
    let Some(kind) = item["mediaType"].as_str() else {
        return 0;
    };
    let cast = credits(item, "cast")
        .iter()
        .filter(|id| evidence.contains_key(&(kind.to_owned(), "cast", **id)))
        .count();
    let directors = credits(item, "director")
        .iter()
        .filter(|id| evidence.contains_key(&(kind.to_owned(), "director", **id)))
        .count();
    cast + 2 * directors
}

fn apply_details(item: &mut Value, detail: &Value) -> bool {
    let Some(id) = item["id"].as_u64().filter(|id| *id > 0) else {
        return false;
    };
    if detail["id"].as_u64() != Some(id) {
        return false;
    }
    let status = detail.pointer("/mediaInfo/status").and_then(Value::as_u64);
    let status_4k = detail
        .pointer("/mediaInfo/status4k")
        .and_then(Value::as_u64);
    if [status, status_4k]
        .into_iter()
        .flatten()
        .any(|value| (2..=5).contains(&value))
    {
        item["discoveryExcluded"] = json!(true);
    }
    let cast: Vec<_> = credits(detail, "cast")
        .into_iter()
        .map(|id| json!({"id": id}))
        .collect();
    let crew: Vec<_> = credits(detail, "director")
        .into_iter()
        .map(|id| json!({"id": id, "job": "Director"}))
        .collect();
    item["credits"] = json!({"cast": cast, "crew": crew});
    true
}

// Share the detail budget across formats without changing their ranked order.
fn detail_indices(items: &[Value], limit: usize) -> Vec<usize> {
    let mut movies = (0..items.len()).filter(|&i| items[i]["mediaType"] == "movie");
    let mut series = (0..items.len()).filter(|&i| profile::tv_category(&items[i]) == "tv");
    let mut anime = (0..items.len()).filter(|&i| profile::tv_category(&items[i]) == "anime");
    let mut selected = Vec::new();
    while selected.len() < limit {
        let before = selected.len();
        for next in [movies.next(), series.next(), anime.next()]
            .into_iter()
            .flatten()
        {
            selected.push(next);
            if selected.len() == limit {
                break;
            }
        }
        if selected.len() == before {
            break;
        }
    }
    selected
}

/// Read-only, identity-checked detail enrichment of at most 12 candidates.
/// Incomplete results never imply that a title is absent from Seerr.
pub(super) async fn enrich(
    client: &ArrClient<'_>,
    items: &mut Vec<Value>,
    evidence: &Evidence,
    overall: tokio::time::Instant,
) -> usize {
    if evidence.is_empty() {
        return 0;
    }
    let mut verified = 0;
    // Keep an overall budget: a slow provider must not delay Discovery for
    // twelve consecutive request timeouts.
    let limit = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    let deadline = overall.min(limit);
    for index in detail_indices(items, 12) {
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        let item = &mut items[index];
        let (Some(kind), Some(id)) = (item["mediaType"].as_str(), item["id"].as_u64()) else {
            continue;
        };
        if !matches!(kind, "movie" | "tv") || id == 0 {
            continue;
        }
        let per_item = tokio::time::Instant::now() + std::time::Duration::from_millis(650);
        let path = format!("/api/v1/{kind}/{id}");
        let response = tokio::time::timeout_at(
            deadline.min(per_item),
            client.get_json::<Value>(&path, ERRORS),
        )
        .await;
        if let Ok(Ok(detail)) = response {
            if apply_details(item, &detail) {
                verified += 1;
            }
        }
    }
    items.retain(|item| item["discoveryExcluded"] != true);
    verified
}

pub(super) fn rank(items: &mut [Value], evidence: &Evidence) {
    for item in items.iter_mut() {
        if item["reason"] == "provider_trending" && score(item, evidence) > 0 {
            item["reason"] = json!("observed_people_overlap");
        }
    }
    items.sort_by_key(|item| {
        let priority = match item["reason"].as_str() {
            Some("observed_media_similarity") => 0,
            Some("observed_collection") => 1,
            Some("observed_people_overlap") => 2,
            Some("observed_genre_overlap") => 3,
            Some("server_format_signal") => 4,
            _ => 5,
        };
        (priority, std::cmp::Reverse(score(item, evidence)))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_budget_includes_each_available_category() {
        let mut items = vec![json!({"mediaType":"movie"}); 15];
        items.push(json!({"mediaType":"tv"}));
        items.push(json!({"mediaType":"tv","genreIds":[16],"originCountry":["JP"]}));
        assert_eq!(detail_indices(&items, 4), vec![0, 15, 16, 1]);
        assert_eq!(detail_indices(&items, 12).len(), 12);
        assert!(detail_indices(&items, 0).is_empty());
    }

    #[test]
    fn identities_use_exact_tmdb_person_ids_and_verified_parent() {
        let detail = json!({"id":10,"credits":{"cast":[{"id":7},{"id":7}],"crew":[{"id":9,"job":"Director"}]}});
        let evidence = observe(&[
            ("movie".into(), 10, detail.clone()),
            ("movie".into(), 10, detail),
        ]);
        assert_eq!(evidence.get(&("movie".to_owned(), "cast", 7)), Some(&1));
        assert_eq!(evidence.get(&("movie".to_owned(), "director", 9)), Some(&1));
        let mut results = [
            json!({"mediaType":"movie","reason":"provider_trending","credits":{"cast":[{"id":7}],"crew":[{"id":9,"job":"Director"}]}}),
            json!({"mediaType":"movie","reason":"provider_trending","credits":{"cast":[{"id":70}]}}),
        ];
        rank(&mut results, &evidence);
        assert_eq!(results[0]["reason"], "observed_people_overlap");
        assert_eq!(results[1]["reason"], "provider_trending");
    }

    #[test]
    fn candidate_enrichment_requires_exact_media_identity() {
        let mut item = json!({"id":42,"mediaType":"movie"});
        assert!(!apply_details(
            &mut item,
            &json!({"id":43,"credits":{"cast":[{"id":7}]}})
        ));
        assert!(item.get("credits").is_none());
        assert!(apply_details(
            &mut item,
            &json!({"id":42,"credits":{"cast":[{"id":7},{"id":7}],"crew":[{"id":9,"job":"Director"},{"id":8,"job":"Writer"}]}})
        ));
        assert_eq!(item["credits"]["cast"], json!([{"id":7}]));
        assert_eq!(item["credits"]["crew"], json!([{"id":9,"job":"Director"}]));
    }

    #[test]
    fn candidate_detail_status_cannot_be_mistaken_for_absence() {
        let mut item = json!({"id":42,"mediaType":"tv"});
        assert!(apply_details(
            &mut item,
            &json!({"id":42,"mediaInfo":{"status":4},"credits":{}})
        ));
        assert_eq!(item["discoveryExcluded"], true);
        let mut unknown = json!({"id":43,"mediaType":"movie"});
        assert!(apply_details(&mut unknown, &json!({"id":43})));
        assert!(unknown.get("discoveryExcluded").is_none());
    }

    #[test]
    fn unverified_or_cross_role_people_do_not_match() {
        let observed = json!({"id":10,"credits":{"cast":[{"id":7}],
            "crew":[{"id":9,"job":"Director"},{"id":8,"job":"Writer"}]}});
        let evidence = observe(&[("movie".into(), 10, observed)]);
        let mut results = [
            json!({"mediaType":"tv","reason":"provider_trending",
                "credits":{"cast":[{"id":7}],"crew":[{"id":9,"job":"Director"}]}}),
            json!({"mediaType":"movie","reason":"provider_trending",
                "credits":{"cast":[{"id":9}],"crew":[{"id":7,"job":"Director"},{"id":8,"job":"Writer"}]}}),
        ];
        rank(&mut results, &evidence);
        assert!(results
            .iter()
            .all(|item| item["reason"] == "provider_trending"));
    }

    #[test]
    fn mismatched_media_identity_never_creates_evidence() {
        let evidence = observe(&[(
            "movie".into(),
            10,
            json!({"id":11,"credits":{"cast":[{"id":7}]}}),
        )]);
        assert!(evidence.is_empty());
    }
}
