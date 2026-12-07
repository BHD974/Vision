use super::*;

#[derive(Deserialize)]
pub(crate) struct SampleQuery {
    hours: Option<u64>,
}

pub(crate) async fn samples(
    State(c): State<Shared>,
    axum::extract::Query(query): axum::extract::Query<SampleQuery>,
) -> Result<Json<Value>, ApiError> {
    let file = path(&c);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let hours = query.hours.unwrap_or(24).clamp(1, 8784);
    let stride = (hours * 60).div_ceil(2880).max(1) * 60;
    let samples = tokio::task::spawn_blocking(move || {
        read_samples(&file, now.saturating_sub(hours * 3600), stride)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or_else(|| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Observations indisponibles",
        )
    })?;
    Ok(Json(
        json!({"items":samples,"intervalSeconds":stride,"retentionHours":8784}),
    ))
}
