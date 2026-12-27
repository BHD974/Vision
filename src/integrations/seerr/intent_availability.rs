use super::*;

const MEDIA_STATUS_UNKNOWN: u64 = 1;

pub(super) fn verify_availability(intent: &RequestIntent, media: &Value) -> Result<(), ApiError> {
    let info = media
        .get("mediaInfo")
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Disponibilité Seerr inconnue"))?;
    if info.is_null() {
        return Ok(());
    }
    let key = if intent.is4k { "status4k" } else { "status" };
    let status = info.get(key).and_then(Value::as_u64);
    if let Some(selected) = &intent.seasons {
        if status == Some(4) {
            require_missing_seasons(info, key, selected)?;
        } else if status != Some(MEDIA_STATUS_UNKNOWN) {
            return Err(error(
                StatusCode::CONFLICT,
                "Disponibilité Seerr incertaine",
            ));
        } else if info["seasons"].as_array().is_some_and(|s| !s.is_empty()) {
            require_missing_seasons(info, key, selected)?;
        }
    } else if status != Some(MEDIA_STATUS_UNKNOWN) {
        return Err(error(
            StatusCode::CONFLICT,
            "Média déjà demandé, disponible ou statut incertain",
        ));
    }
    let requests = info
        .get("requests")
        .and_then(Value::as_array)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Demandes Seerr inconnues"))?;
    if requests.iter().any(|request| conflicts(intent, request)) {
        return Err(error(StatusCode::CONFLICT, "Demande Seerr déjà existante"));
    }
    Ok(())
}

fn require_missing_seasons(info: &Value, key: &str, selected: &[u64]) -> Result<(), ApiError> {
    let unavailable = || error(StatusCode::CONFLICT, "Saisons indisponibles ou incertaines");
    let rows = info["seasons"].as_array().ok_or_else(unavailable)?;
    for &number in selected {
        let mut matches = rows.iter().filter(|row| row["seasonNumber"] == number);
        let row = matches.next().ok_or_else(unavailable)?;
        if row[key] != MEDIA_STATUS_UNKNOWN || matches.next().is_some() {
            return Err(unavailable());
        }
    }
    Ok(())
}

fn conflicts(intent: &RequestIntent, request: &Value) -> bool {
    let Some(format) = request["is4k"].as_bool() else {
        return true;
    };
    if format != intent.is4k {
        return false;
    }
    let (Some(selected), Some(rows)) = (&intent.seasons, request["seasons"].as_array()) else {
        return true;
    };
    let mut seen = std::collections::BTreeSet::new();
    rows.is_empty()
        || rows.iter().any(|row| {
            let number = row["seasonNumber"].as_u64().unwrap_or_default();
            number == 0 || !seen.insert(number) || selected.contains(&number)
        })
}

/// Missing mediaInfo requires independent, complete media and request scans.
pub(super) async fn verify_availability_with_requests(
    client: &ArrClient<'_>,
    intent: &RequestIntent,
    media: &Value,
) -> Result<(), ApiError> {
    if media["mediaInfo"].is_object() {
        return verify_availability(intent, media);
    }
    if media.get("mediaInfo").is_some_and(|info| !info.is_null()) {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Informations média Seerr invalides",
        ));
    }
    const MAX_REQUEST_SCAN_PAGES: u64 = 10;
    const REQUEST_SCAN_PAGE_SIZE: u64 = 50;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut total = None;
    let mut seen = std::collections::BTreeSet::new();
    let incomplete = || error(StatusCode::BAD_GATEWAY, "Demandes Seerr incomplètes");
    for page in 0..MAX_REQUEST_SCAN_PAGES {
        let page_deadline =
            deadline.min(tokio::time::Instant::now() + std::time::Duration::from_secs(2));
        let response: Value = tokio::time::timeout_at(
            page_deadline,
            client.get_json_with_query(
                "/api/v1/request",
                &[
                    ("take", REQUEST_SCAN_PAGE_SIZE),
                    ("skip", page * REQUEST_SCAN_PAGE_SIZE),
                ],
                MEDIA_READ_ERRORS,
            ),
        )
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Vérification Seerr expirée"))??;
        // An unidentifiable request means the fallback scan cannot prove absence.
        // Never interpret missing media identity as a different title.
        let count = response["pageInfo"]["results"]
            .as_u64()
            .ok_or_else(incomplete)?;
        let rows = response["results"].as_array().ok_or_else(incomplete)?;
        if total
            .replace(count)
            .is_some_and(|previous| previous != count)
            || response["pageInfo"]["page"].as_u64() != Some(page + 1)
            || response["pageInfo"]["pageSize"].as_u64() != Some(REQUEST_SCAN_PAGE_SIZE)
            || rows.len() as u64
                != count
                    .saturating_sub(page * REQUEST_SCAN_PAGE_SIZE)
                    .min(REQUEST_SCAN_PAGE_SIZE)
        {
            return Err(incomplete());
        }
        for request in rows {
            let request_id = request["id"]
                .as_u64()
                .filter(|id| *id > 0)
                .ok_or_else(incomplete)?;
            if !seen.insert(request_id) {
                return Err(incomplete());
            }
            let kind = request.get("type").and_then(Value::as_str);
            let id = request.pointer("/media/tmdbId").and_then(Value::as_u64);
            if !matches!(kind, Some("movie" | "tv")) || id.is_none_or(|id| id == 0) {
                return Err(error(StatusCode::BAD_GATEWAY, "Demandes Seerr incomplètes"));
            }
            if kind == Some(intent.media_type.as_str()) && id == Some(intent.media_id) {
                return Err(error(StatusCode::CONFLICT, "Demande Seerr déjà existante"));
            }
        }
        if seen.len() as u64 == count {
            return verify_media_registry(client, intent, deadline).await;
        }
    }
    Err(error(
        StatusCode::CONFLICT,
        "Historique des demandes Seerr trop volumineux : disponibilité non vérifiable",
    ))
}

async fn verify_media_registry(
    client: &ArrClient<'_>,
    intent: &RequestIntent,
    deadline: tokio::time::Instant,
) -> Result<(), ApiError> {
    const PAGE_SIZE: u64 = 100;
    const MAX_PAGES: u64 = 100;
    let unknown = || error(StatusCode::BAD_GATEWAY, "Catalogue Seerr incomplet");
    let mut total = None;
    let mut seen = std::collections::BTreeSet::new();
    for page in 0..MAX_PAGES {
        let response: Value = tokio::time::timeout_at(
            deadline,
            client.get_json_with_query(
                "/api/v1/media",
                &[("take", PAGE_SIZE), ("skip", page * PAGE_SIZE)],
                MEDIA_READ_ERRORS,
            ),
        )
        .await
        .map_err(|_| unknown())??;
        let count = response["pageInfo"]["results"]
            .as_u64()
            .ok_or_else(unknown)?;
        if total
            .replace(count)
            .is_some_and(|previous| previous != count)
            || response["pageInfo"]["page"].as_u64() != Some(page + 1)
            || response["pageInfo"]["pageSize"].as_u64() != Some(PAGE_SIZE)
        {
            return Err(unknown());
        }
        let rows = response["results"].as_array().ok_or_else(unknown)?;
        if rows.len() as u64 != count.saturating_sub(page * PAGE_SIZE).min(PAGE_SIZE) {
            return Err(unknown());
        }
        for row in rows {
            let id = row["id"]
                .as_u64()
                .filter(|id| *id > 0)
                .ok_or_else(unknown)?;
            let tmdb = row["tmdbId"]
                .as_u64()
                .filter(|id| *id > 0)
                .ok_or_else(unknown)?;
            let kind = row["mediaType"].as_str().ok_or_else(unknown)?;
            if !seen.insert(id) || !matches!(kind, "movie" | "tv") {
                return Err(unknown());
            }
            if tmdb == intent.media_id && kind == intent.media_type {
                return Err(error(
                    StatusCode::CONFLICT,
                    "Média déjà enregistré dans Seerr",
                ));
            }
        }
        if seen.len() as u64 == count {
            return Ok(());
        }
    }
    Err(unknown())
}
