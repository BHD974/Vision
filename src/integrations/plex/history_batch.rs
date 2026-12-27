//! Resolve only requested Plex identities. Never correlate by array position.
use super::*;
use tokio::time::{timeout_at, Instant};

type Candidate = (String, u64, &'static str);
const BATCH_SIZE: usize = 16;
const REQUEST_LIMIT: usize = 32;

fn extract(data: &Value, id: u64, kind: &str) -> Option<Value> {
    let rows = data.pointer("/MediaContainer/Metadata")?.as_array()?;
    let mut matching = rows.iter().filter(|row| {
        super::super::history_ids::media_id(row).and_then(|v| v.parse::<u64>().ok()) == Some(id)
    });
    let row = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    project_row(row, id, kind)
}

pub(super) async fn collect(
    settings: &RadarrSettings,
    policy: NetworkPolicy,
    candidates: &[Candidate],
    deadline: Instant,
) -> (Vec<(String, Option<Value>)>, u64) {
    let mut result = Vec::new();
    if candidates.is_empty() || Instant::now() >= deadline {
        return (result, 0);
    }
    let open = super::super::client::Reader::new(settings, policy);
    let Ok(Some(reader)) = timeout_at(deadline, open).await else {
        return (result, 0);
    };
    let mut width = BATCH_SIZE;
    for _ in 0..REQUEST_LIMIT {
        let remaining = &candidates[result.len()..];
        let now = Instant::now();
        if remaining.is_empty() || now >= deadline {
            break;
        }
        let group = &remaining[..width.min(remaining.len())];
        let ids = group.iter().map(|(_, id, _)| id.to_string());
        let keys = ids.collect::<Vec<_>>().join(",");
        let path = format!("/library/metadata/{keys}?includeGuids=1");
        let end = deadline.min(now + std::time::Duration::from_secs(LOOKUP_TIMEOUT_SECONDS));
        let response = timeout_at(end, reader.page(&path)).await;
        if let Ok(Err((StatusCode::TOO_MANY_REQUESTS, Json(data)))) = &response {
            const MIN_DELAY: u64 = 60;
            let delay = if data["manualRetry"] == true {
                CACHE_TTL_SECONDS
            } else {
                let seconds = data["retryAfter"].as_u64().unwrap_or_default();
                seconds.max(MIN_DELAY)
            };
            let retry_at = crate::security::session::now().saturating_add(delay);
            return (result, retry_at);
        }
        let data = response.ok().and_then(Result::ok).unwrap_or_default();
        let mut values: Vec<_> = group
            .iter()
            .map(|(_, id, kind)| {
                if group.len() == 1 {
                    project(&data, *id, kind)
                } else {
                    extract(&data, *id, kind)
                }
            })
            .collect();
        // Some servers omit tags from multi-key responses only.
        let sparse = values
            .iter()
            .flatten()
            .all(|row| row["genres"].is_null() && row["show"].is_null());
        if group.len() > 1 && (sparse || values.iter().flatten().count() < 2) {
            width = 1;
            continue;
        }
        let stamp = crate::security::session::now();
        for value in values.iter_mut().flatten() {
            value["observedAt"] = json!(stamp);
        }
        for ((key, _, _), value) in group.iter().zip(values) {
            result.push((key.clone(), value));
        }
    }
    (result, 0)
}

#[test]
fn batch_joins_by_unique_key_and_type_only() {
    let first = json!({"ratingKey":"1","type":"movie","Genre":[{"tag":"Crime"}]});
    let other = json!({"ratingKey":"2","type":"show"});
    let page = json!({"MediaContainer":{"Metadata":[other,first]}});
    let found = extract(&page, 1, "movie").unwrap();
    assert_eq!(found["genres"], json!(["Crime"]));
    assert!(extract(&page, 2, "movie").is_none());
    assert!(extract(&page, 3, "movie").is_none());
    let duplicate = json!({"MediaContainer":{"Metadata":[first,first]}});
    assert!(extract(&duplicate, 1, "movie").is_none());
}

#[tokio::test]
async fn batched_lookup_resolves_many_events_with_one_request_per_group() {
    use axum::{routing::get, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = std::sync::Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let app = Router::new().route(
        "/library/metadata/:ids",
        get(
            move |axum::extract::Path(ids): axum::extract::Path<String>| async move {
                counter.fetch_add(1, Ordering::SeqCst);
                let rows: Vec<_> = ids
                    .split(',')
                    .rev()
                    .map(|id| json!({"ratingKey":id,"type":"movie","Genre":[{"tag":"Crime"}]}))
                    .collect();
                Json(json!({"MediaContainer":{"Metadata":rows}}))
            },
        ),
    );
    let (url, task) = crate::router_tests::test_server(app).await;
    let settings = RadarrSettings {
        url,
        api_key: "test-token".into(),
    };
    let items: Vec<_> = (0..10_000)
        .map(|n| json!({"kind":"movie","mediaId":(n%64+1).to_string()}))
        .collect();
    let candidates = lookup_candidates(&items, false, &MetadataCache::default());
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    let (result, retry_at) = collect(
        &settings,
        NetworkPolicy::LoopbackTest,
        &candidates,
        deadline,
    )
    .await;
    assert_eq!(retry_at, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    assert_eq!(result.len(), 64);
    for (key, value) in result {
        let row = value.unwrap();
        assert_eq!(key, format!("movie:{}", row["id"]));
        assert_eq!(row["genres"], json!(["Crime"]));
    }
    task.abort();
}

#[tokio::test]
async fn sparse_batch_recovers_genres_from_individual_rows() {
    use axum::{extract::Path, routing::get, Json, Router};
    let app = Router::new().route(
        "/library/metadata/:ids",
        get(|Path(ids): Path<String>| async move {
            let mut rows = Vec::new();
            for id in ids.split(',') {
                let mut row = json!({"ratingKey":id,"type":"show"});
                if !ids.contains(',') {
                    row["Genre"] = json!([{"tag":"Crime"}]);
                }
                rows.push(row);
            }
            Json(json!({"MediaContainer":{"Metadata":rows}}))
        }),
    );
    let (url, task) = crate::router_tests::test_server(app).await;
    let settings = RadarrSettings {
        url,
        api_key: "test-token".into(),
    };
    let candidates = [("show:1".into(), 1, "show"), ("show:2".into(), 2, "show")];
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    let (result, retry_at) = collect(
        &settings,
        NetworkPolicy::LoopbackTest,
        &candidates,
        deadline,
    )
    .await;
    assert_eq!(retry_at, 0);
    assert_eq!(result.len(), 2);
    for (_, value) in result {
        assert_eq!(value.unwrap()["genres"], json!(["Crime"]));
    }
    task.abort();
}

#[tokio::test]
async fn throttled_batch_never_falls_back_to_individual_reads() {
    use axum::{http::StatusCode, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = std::sync::Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let app = Router::new().fallback(move || async move {
        counter.fetch_add(1, Ordering::SeqCst);
        StatusCode::TOO_MANY_REQUESTS
    });
    let (url, task) = crate::router_tests::test_server(app).await;
    let settings = RadarrSettings {
        url,
        api_key: "fixture".into(),
    };
    let candidates = [("show:1".into(), 1, "show"), ("show:2".into(), 2, "show")];
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    let _ = collect(
        &settings,
        NetworkPolicy::LoopbackTest,
        &candidates,
        deadline,
    )
    .await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    task.abort();
}
