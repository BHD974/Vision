use super::connected;
use crate::{error, models::Shared, ApiError};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};

const PAGE_SIZE: u64 = 100;
const MAX_PAGE: u64 = 500;

/// Safe, path-free catalogue metadata returned by Quven 1.5.21 and later.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct InventoryItem {
    media_id: String,
    kind: String,
    title: String,
    year: Option<u32>,
    tmdb_id: Option<u64>,
    imdb_id: Option<String>,
    tvdb_id: Option<u64>,
    added_utc: Option<String>,
    file_count: u64,
    size_bytes: Option<u64>,
    series_id: Option<String>,
    season_number: Option<u32>,
    episode_number: Option<u32>,
    episode_number_end: Option<u32>,
}

/// One bounded catalogue page; missing sizes remain unknown rather than zero.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InventoryPage {
    items: Vec<InventoryItem>,
    total_count: u64,
    page: u64,
    page_size: u64,
}

fn valid_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

fn expected_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "movie" => Some("Movie"),
        "show" => Some("Show"),
        "episode" => Some("Episode"),
        _ => None,
    }
}

fn valid_filter(library: &str, kind: &str, page: u64) -> bool {
    valid_uuid(library) && expected_kind(kind).is_some() && (1..=MAX_PAGE).contains(&page)
}

fn validate_page(result: &InventoryPage, page: u64, kind: &str) -> Result<(), ApiError> {
    let expected = expected_kind(kind)
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Type de média Quven invalide"))?;
    if result.page != page
        || result.page_size != PAGE_SIZE
        || result.items.len() > PAGE_SIZE as usize
        || result.items.iter().any(|item| item.kind != expected)
        || result.total_count < (page - 1) * PAGE_SIZE + result.items.len() as u64
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Inventaire Quven incohérent",
        ));
    }
    Ok(())
}

/// Reads a single authenticated, rate-limited Quven inventory page with no file paths.
///
/// # Errors
/// Returns an error for invalid filters, incompatible Quven responses, or an upstream failure.
pub(crate) async fn list(
    State(c): State<Shared>,
    Path((library, kind, page)): Path<(String, String, u64)>,
) -> Result<Json<InventoryPage>, ApiError> {
    if !valid_filter(&library, &kind, page) {
        return Err(error(StatusCode::BAD_REQUEST, "Pagination Quven invalide"));
    }
    let path = format!(
        "/api/integration/v1/items?libraryId={library}&kind={kind}&page={page}&pageSize={PAGE_SIZE}"
    );
    let result: InventoryPage = connected(&c)
        .await?
        .read_cached(&path, &c.quven_cache)
        .await?;
    validate_page(&result, page, &kind)?;
    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value, Value};

    const LIBRARY: &str = "12345678-1234-1234-1234-123456789abc";

    #[test]
    fn rejects_bad_filters_and_unbounded_scans() {
        assert!(valid_filter(LIBRARY, "movie", 1));
        assert!(valid_filter(LIBRARY, "show", MAX_PAGE));
        assert!(valid_filter(LIBRARY, "episode", 7));
        assert!(!valid_filter("../private", "movie", 1));
        assert!(!valid_filter(LIBRARY, "movie&apiKey=secret", 1));
        assert!(!valid_filter(LIBRARY, "movie", 0));
        assert!(!valid_filter(LIBRARY, "movie", MAX_PAGE + 1));
        assert!(!valid_filter(LIBRARY, "Movie", 1));
    }

    #[test]
    fn preserves_real_catalogue_fields_without_paths_or_secrets() {
        let response = json!({
            "items": [{
                "mediaId": "episode-1", "kind": "Episode", "title": "Secrets",
                "year": null, "tmdbId": null, "imdbId": "tt5753910",
                "tvdbId": 5947018, "addedUtc": "2026-04-11T08:23:51Z",
                "fileCount": 1, "sizeBytes": 2147483648u64,
                "seriesId": LIBRARY, "seasonNumber": 1, "episodeNumber": 1,
                "episodeNumberEnd": null,
                "path": "/mnt/example-media/secret", "apiKey": "private-key"
            }],
            "page": 1, "pageSize": PAGE_SIZE, "totalCount": 1,
            "token": "private-key"
        });
        let result: InventoryPage = serde_json::from_value(response).unwrap();
        assert!(validate_page(&result, 1, "episode").is_ok());
        let serialized = to_value(result).unwrap();
        assert_eq!(serialized["items"][0]["sizeBytes"], 2147483648u64);
        assert_eq!(serialized["items"][0]["addedUtc"], "2026-04-11T08:23:51Z");
        assert_eq!(serialized["items"][0]["seriesId"], LIBRARY);
        assert_eq!(serialized["items"][0]["episodeNumberEnd"], Value::Null);
        let text = serialized.to_string();
        assert!(!text.contains("/mnt/example-media"));
        assert!(!text.contains("private-key"));
    }

    #[test]
    fn unknown_size_is_not_zero_and_inconsistent_pages_fail() {
        let payload = json!({
            "items": [{
                "mediaId": "movie-1", "kind": "Movie", "title": "Example",
                "fileCount": 0
            }],
            "page": 2, "pageSize": PAGE_SIZE, "totalCount": 101
        });
        let result: InventoryPage = serde_json::from_value(payload).unwrap();
        assert_eq!(
            to_value(&result).unwrap()["items"][0]["sizeBytes"],
            Value::Null
        );
        assert!(validate_page(&result, 2, "movie").is_ok());
        assert!(validate_page(&result, 1, "movie").is_err());
        assert!(validate_page(&result, 2, "show").is_err());
        let too_few = InventoryPage {
            total_count: 100,
            ..result
        };
        assert!(validate_page(&too_few, 2, "movie").is_err());
        assert!(serde_json::from_value::<InventoryPage>(json!({
            "items": [{}], "page": 1, "pageSize": PAGE_SIZE, "totalCount": 1
        }))
        .is_err());
    }
}
