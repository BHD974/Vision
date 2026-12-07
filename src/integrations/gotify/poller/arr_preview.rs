use super::*;
use crate::{error, ApiError};
use axum::{http::StatusCode, Json};
use serde_json::{json, Value};

const MAX_PREVIEW_PAGES: usize = 20;

pub(crate) async fn test_import(c: &Shared, kind: &str) -> Result<Json<Value>, ApiError> {
    let source = match kind {
        "movie" => Source::Radarr,
        "series" | "anime" => Source::Sonarr,
        _ => return Err(error(StatusCode::BAD_REQUEST, "Type de test invalide")),
    };
    tokio::time::timeout(std::time::Duration::from_secs(60), preview(c, source, kind))
        .await
        .map_err(|_| error(StatusCode::GATEWAY_TIMEOUT, "Recherche de test expirée"))?
}

async fn preview(c: &Shared, source: Source, kind: &str) -> Result<Json<Value>, ApiError> {
    let unavailable = |_| error(StatusCode::BAD_GATEWAY, "Historique ARR indisponible");
    let preferences = preferences_file(c)
        .load_or_default()
        .await
        .map_err(|_| error(StatusCode::SERVICE_UNAVAILABLE, "Préférences indisponibles"))?;
    preferences.validate()?;
    let settings = settings_for(c, source)
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Source ARR non configurée"))?;
    let client = ArrClient::new(&settings, c.network_policy)
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Source ARR inaccessible"))?;
    let language = crate::i18n::notification_language(c).await;
    let mut series_types = BTreeMap::new();
    for page in 1..=MAX_PREVIEW_PAGES {
        let mut records = arr_history::fetch_page(&client, source, page)
            .await
            .map_err(unavailable)?
            .records;
        let short = records.len() < MAX_HISTORY_RECORDS;
        records.sort_by_key(|event| std::cmp::Reverse(event.id));
        for event in records {
            let Some(id) = import_identity(source, &event) else {
                continue;
            };
            let category = match source {
                Source::Radarr => "movie_import",
                Source::Sonarr => {
                    let Some(series_id) = event.series_id else {
                        continue;
                    };
                    let series_type = if let Some(known) = series_types.get(&series_id) {
                        *known
                    } else {
                        let found = arr_classify::series_type(&client, series_id)
                            .await
                            .map_err(unavailable)?;
                        series_types.insert(series_id, found);
                        found
                    };
                    match series_type {
                        Some(arr_classify::SeriesType::Anime) if kind == "anime" => {
                            "anime_episode_import"
                        }
                        Some(arr_classify::SeriesType::Standard) if kind == "series" => {
                            "episode_import"
                        }
                        _ => continue,
                    }
                }
                Source::Lidarr => continue,
            };
            let item = RecentItem {
                id,
                title: arr_metadata::describe(
                    &client,
                    source,
                    &event,
                    event.source_title.as_deref().unwrap_or("Média importé"),
                    preferences.include_artwork,
                    &language,
                )
                .await,
                kind: category.to_owned(),
                added_at: event.id,
            };
            let (title, body) = arr_dispatch::localized_message(&[item], &language);
            post_message(c, &format!("{title} · Test"), &body, preferences.priority).await?;
            return Ok(Json(json!({"sent":true,"kind":kind})));
        }
        if short {
            break;
        }
    }
    Err(error(
        StatusCode::NOT_FOUND,
        "Aucun import correspondant dans la fenêtre de recherche (2 000 événements maximum)",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejects_unknown_kind_and_unconfigured_source() {
        let c = crate::router_tests::test_state(std::path::Path::new("/unused-test-config"));
        assert_eq!(
            test_import(&c, "invalid").await.unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            test_import(&c, "movie").await.unwrap_err().0,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }
}
