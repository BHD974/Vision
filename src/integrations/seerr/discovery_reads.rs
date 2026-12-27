use super::*;
use std::time::Duration;
use tokio::time::{timeout_at, Instant};

const PAGE_ITEMS: usize = 20;
const BATCH: usize = 3;
const ITEM_TIMEOUT: Duration = Duration::from_secs(2);

async fn recommendations(
    client: &ArrClient<'_>,
    seed: Option<&(&str, u64)>,
    deadline: Instant,
) -> Option<Vec<Value>> {
    let &(kind, id) = seed?;
    if Instant::now() >= deadline {
        return None;
    }
    let path = format!("/api/v1/{kind}/{id}/recommendations");
    let query = &[("page", "1")];
    let request = client.get_json_with_text_query::<SearchResponse>(&path, query, ERRORS);
    let response = timeout_at(deadline.min(Instant::now() + ITEM_TIMEOUT), request)
        .await
        .ok()?
        .ok()?;
    let mut items = Vec::new();
    for mut item in response.results.into_iter().take(PAGE_ITEMS) {
        if item["mediaType"].as_str().is_some_and(|v| v != kind) {
            continue;
        }
        if let Some(object) = item.as_object_mut() {
            object.insert("mediaType".into(), json!(kind));
            object.insert("discoverySeed".into(), json!(id));
            items.push(item);
        }
    }
    Some(items)
}

/// Keeps provider order and successful siblings when one recommendation stalls.
pub(super) async fn related(
    client: &ArrClient<'_>,
    seeds: &[(&str, u64)],
    deadline: Instant,
) -> (Vec<Value>, usize) {
    let seeds = &seeds[..seeds.len().min(MAX_SIMILAR_SEEDS)];
    let mut results = Vec::new();
    let mut completed = 0;
    for batch in seeds.chunks(BATCH) {
        if Instant::now() >= deadline {
            break;
        }
        let (a, b, c) = tokio::join!(
            recommendations(client, batch.first(), deadline),
            recommendations(client, batch.get(1), deadline),
            recommendations(client, batch.get(2), deadline),
        );
        for items in [a, b, c].into_iter().flatten() {
            completed += 1;
            results.extend(items);
        }
    }
    (results, completed)
}

/// Retains completed pages even when the next page fails or exceeds the shared deadline.
pub(super) async fn pages(
    client: &ArrClient<'_>,
    anime: bool,
    deadline: Instant,
) -> (Vec<Value>, usize, bool) {
    let mut items = Vec::new();
    let mut pages = 0;
    let mut expected = None;
    let path = if anime {
        "/api/v1/discover/tv"
    } else {
        "/api/v1/discover/trending"
    };
    let limit = if anime { 2 } else { TREND_PAGES.len() };
    for page in TREND_PAGES.iter().take(limit) {
        if Instant::now() >= deadline {
            return (items, pages, false);
        }
        let mut query = vec![("page", *page)];
        if anime {
            query.extend([("genre", "16"), ("language", "ja")]);
        }
        let read = client.get_json_with_text_query::<SearchResponse>(path, &query, ERRORS);
        let Ok(Ok(response)) = timeout_at(deadline, read).await else {
            return (items, pages, false);
        };
        if !consistent_page(&response, pages, expected) {
            return (items, pages, false);
        }
        expected = Some(response.total_pages);
        pages += 1;
        if response.results.is_empty() {
            break;
        }
        for mut item in response.results {
            if anime {
                if !item.is_object() {
                    continue;
                }
                if item["mediaType"].is_null() {
                    item["mediaType"] = json!("tv");
                }
                if profile::tv_category(&item) != "anime" {
                    continue;
                }
            }
            items.push(item);
        }
        if response.page >= response.total_pages {
            break;
        }
    }
    (items, pages, true)
}

fn consistent_page(response: &SearchResponse, pages: usize, expected: Option<u32>) -> bool {
    response.page as usize == pages + 1
        && expected.is_none_or(|total| total == response.total_pages)
        && response.results.len() <= PAGE_ITEMS
        && if response.results.is_empty() {
            pages == 0 && response.total_pages <= 1
        } else {
            response.total_pages >= response.page
        }
}

#[cfg(test)]
#[test]
fn incomplete_or_oversized_trend_pages_preserve_only_prior_results() {
    let mut page = SearchResponse {
        page: 2,
        total_pages: 3,
        results: vec![json!({})],
    };
    assert!(consistent_page(&page, 1, Some(3)));
    assert!(!consistent_page(&page, 1, Some(4)));
    assert!(!consistent_page(&page, 0, None));
    page.results.clear();
    assert!(!consistent_page(&page, 1, Some(3)));
    page.results.resize(PAGE_ITEMS + 1, Value::Null);
    assert!(!consistent_page(&page, 1, Some(3)));
}
