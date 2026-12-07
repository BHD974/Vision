use super::*;

/// Lists recently added available media, without exposing upstream private fields.
pub(crate) async fn recently_added(State(config): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = config
        .seerr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Seerr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let response: RequestList = client
        .get_json_with_text_query(
            "/api/v1/media",
            &[
                ("filter", "allavailable"),
                ("sort", "mediaAdded"),
                ("take", "12"),
            ],
            ERRORS,
        )
        .await?;
    let results: Vec<_> = response
        .results
        .iter()
        .take(12)
        .filter_map(|item| {
            let kind = item.get("mediaType")?.as_str()?;
            let id = item.get("tmdbId")?.as_u64().filter(|id| *id > 0)?;
            if !matches!(kind, "movie" | "tv") {
                return None;
            }
            Some(json!({"id": id, "mediaType": kind}))
        })
        .collect();
    Ok(Json(json!({"results": results})))
}
