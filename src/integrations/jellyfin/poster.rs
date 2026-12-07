use super::*;

pub(crate) async fn image(
    State(c): State<Shared>,
    Path(id): Path<String>,
) -> Result<axum::response::Response, ApiError> {
    use axum::response::IntoResponse;
    if !valid_item_id(&id) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Identifiant Jellyfin invalide",
        ));
    }
    let s = c
        .jellyfin
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Jellyfin non configuré"))?;
    if !valid_settings(&s, c.network_policy) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Configuration Jellyfin invalide",
        ));
    }
    let mut response = safe_client_with_policy(&s.url, c.network_policy)
        .await?
        .get(format!(
            "{}/Items/{id}/Images/Primary?maxWidth=400",
            s.url.trim_end_matches('/')
        ))
        .header(header::AUTHORIZATION, authorization(&s)?)
        .send()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Affiche Jellyfin indisponible"))?;
    if !response.status().is_success() {
        return Err(error(StatusCode::NOT_FOUND, "Affiche Jellyfin absente"));
    }
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    if !matches!(
        content_type.as_str(),
        "image/jpeg" | "image/png" | "image/webp"
    ) {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Format d’affiche Jellyfin invalide",
        ));
    }
    const MAX_BYTES: usize = 5 * 1024 * 1024;
    if response
        .content_length()
        .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Affiche Jellyfin trop volumineuse",
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "Affiche Jellyfin interrompue"))?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_BYTES {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Affiche Jellyfin trop volumineuse",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "private, no-store".to_owned()),
        ],
        bytes,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poster_urls_accept_only_item_ids() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(
            poster_url(Some(id)),
            Some(format!("/api/jellyfin/poster/{id}"))
        );
        assert!(poster_url(Some("../System/Info")).is_none());
        assert!(poster_url(Some("https://example.com")).is_none());
        assert!(poster_url(None).is_none());
    }
}
