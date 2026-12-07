use super::*;

/// Summarizes historical playback demand without extrapolating future capacity.
pub(crate) async fn predictive_summary(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let file = path(&c);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let samples = tokio::task::spawn_blocking(move || {
        read_samples(&file, now.saturating_sub(14 * 86400), 60)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or_else(|| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Historique prédictif indisponible",
        )
    })?;
    let records: Vec<crate::domain::predictive::Observation> = samples
        .into_iter()
        .map(|sample| crate::domain::predictive::Observation {
            time: sample.time,
            plex: sample.plex.map(|v| crate::domain::predictive::Playback {
                sessions: v.sessions,
                transcodes: v.transcodes,
                bandwidth_kbps: v.bandwidth_kbps,
            }),
            quven: sample.quven.map(|v| crate::domain::predictive::Playback {
                sessions: v.sessions,
                transcodes: v.transcodes,
                bandwidth_kbps: v.bandwidth_kbps,
            }),
        })
        .collect();
    let (queue_history, storage_history, tdarr_history) = tokio::join!(
        super::queue::history(&c, now),
        super::storage::history(&c, now),
        super::tdarr_history::history(&c, now)
    );
    let mut response = serde_json::to_value(crate::domain::predictive::summarize(&records, now))
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Rapport prédictif invalide",
            )
        })?;
    response["queues"] = serde_json::to_value(queue_history).map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Mesures de file invalides",
        )
    })?;
    response["storage"] = serde_json::to_value(storage_history).map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Mesures de stockage invalides",
        )
    })?;
    response["tdarr"] = serde_json::to_value(tdarr_history)
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Mesures Tdarr invalides"))?;
    Ok(Json(response))
}
