use super::connected;
use crate::{error, models::Shared, ApiError};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};

const PAGE_SIZE: u64 = 50;
const MAX_PAGE: u64 = 200;

#[derive(Deserialize)]
pub(crate) struct ImprovableFilter {
    language: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct SeasonFinding {
    season_number: u64,
    count: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Finding {
    reason: String,
    count: u64,
    quality: Option<String>,
    #[serde(default)]
    seasons: Vec<SeasonFinding>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ReasonCount {
    reason: String,
    count: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ImprovableTitle {
    media_id: String,
    kind: String,
    title: String,
    year: Option<u64>,
    tmdb_id: Option<u64>,
    imdb_id: Option<String>,
    tvdb_id: Option<u64>,
    poster_url: Option<String>,
    #[serde(default)]
    findings: Vec<Finding>,
}

/// A bounded, read-only Quven improvement summary with no media paths.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImprovablePage {
    items: Vec<ImprovableTitle>,
    total_count: u64,
    page: u64,
    page_size: u64,
    #[serde(default)]
    reasons: Vec<ReasonCount>,
    language: Option<String>,
    subtitle_files_unread: Option<bool>,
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

fn valid_filter(library: &str, reason: &str, page: u64, language: Option<&str>) -> bool {
    if !valid_uuid(library) || !(1..=MAX_PAGE).contains(&page) {
        return false;
    }
    match reason {
        "low_resolution" | "redundant_version" => language.is_none(),
        "missing_audio" | "missing_subtitles" => {
            matches!(language, Some("fr" | "en"))
        }
        _ => false,
    }
}

/// Lists Quven-reported improvement candidates after validating the exact upstream query.
pub(crate) async fn list(
    State(c): State<Shared>,
    Path((library, reason, page)): Path<(String, String, u64)>,
    Query(query): Query<ImprovableFilter>,
) -> Result<Json<ImprovablePage>, ApiError> {
    if !valid_filter(&library, &reason, page, query.language.as_deref()) {
        return Err(error(StatusCode::BAD_REQUEST, "Filtre Quven invalide"));
    }
    let mut path = format!(
        "/api/integration/v1/improvable?libraryId={library}&reason={reason}&page={page}&pageSize={PAGE_SIZE}"
    );
    if let Some(language) = query.language {
        path.push_str("&language=");
        path.push_str(&language);
    }
    let result: ImprovablePage = connected(&c)
        .await?
        .read_cached(&path, &c.quven_cache)
        .await?;
    if result.page != page
        || result.page_size != PAGE_SIZE
        || result.items.len() > PAGE_SIZE as usize
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Pagination Quven incohérente",
        ));
    }
    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_ambiguous_or_unbounded_improvement_queries() {
        let id = "12345678-1234-1234-1234-123456789abc";
        assert!(valid_filter(id, "low_resolution", 1, None));
        assert!(valid_filter(id, "missing_audio", 2, Some("fr")));
        assert!(!valid_filter(id, "missing_audio", 1, None));
        assert!(!valid_filter(id, "missing_audio", 1, Some("fr&key=x")));
        assert!(!valid_filter(id, "low_resolution", 1, Some("fr")));
        assert!(!valid_filter(id, "not_valid", 1, None));
        assert!(!valid_filter(id, "low_resolution", 201, None));
        assert!(!valid_filter("../private", "low_resolution", 1, None));
    }

    #[test]
    fn projection_keeps_catalogue_identity_without_paths_or_extra_fields() {
        let data = json!({
            "items": [{
                "mediaId": "id", "kind": "Movie", "title": "Film",
                "year": 2020, "tmdbId": 15, "imdbId": "tt123",
                "tvdbId": null, "posterUrl": null,
                "path": "/private", "findings": [{
                    "reason": "low_resolution", "count": 1, "quality": "720p",
                    "seasons": []
                }]
            }],
            "totalCount": 1, "page": 1, "pageSize": 50,
            "reasons": [{"reason": "low_resolution", "count": 1}],
            "language": null, "subtitleFilesUnread": false, "apiKey": "secret"
        });
        let result: ImprovablePage = serde_json::from_value(data).unwrap();
        let projected = serde_json::to_value(result).unwrap();
        assert_eq!(projected["items"][0]["findings"][0]["quality"], "720p");
        assert!(projected["items"][0].get("path").is_none());
        assert!(projected.get("apiKey").is_none());
    }
}
