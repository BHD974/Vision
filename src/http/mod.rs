pub(crate) mod static_assets;
#[path = "../theme_studio.rs"]
pub(crate) mod theme_studio;

/// Reads a response body with a strict size limit, including chunked responses.
pub(crate) async fn bounded_body(
    mut response: reqwest::Response,
    limit: usize,
    too_large: impl Fn() -> crate::ApiError,
    interrupted: impl Fn() -> crate::ApiError,
) -> Result<Vec<u8>, crate::ApiError> {
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| interrupted())? {
        if bytes.len().saturating_add(chunk.len()) > limit {
            return Err(too_large());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
