use crate::*;
use axum::{
    body::Bytes,
    http::HeaderValue,
    response::{IntoResponse, Response},
};

const MAX_ARTWORK_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy)]
enum Artwork {
    Login,
    Hero,
    Sidebar,
    Footer,
    Logo,
    Favicon,
}

impl Artwork {
    const ALL: [Self; 6] = [
        Self::Login,
        Self::Hero,
        Self::Sidebar,
        Self::Footer,
        Self::Logo,
        Self::Favicon,
    ];

    fn parse(value: &str) -> Option<Self> {
        match value {
            "login" => Some(Self::Login),
            "hero" => Some(Self::Hero),
            "sidebar" => Some(Self::Sidebar),
            "footer" => Some(Self::Footer),
            "logo" => Some(Self::Logo),
            "favicon" => Some(Self::Favicon),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::Hero => "hero",
            Self::Sidebar => "sidebar",
            Self::Footer => "footer",
            Self::Logo => "logo",
            Self::Favicon => "favicon",
        }
    }

    fn filename(self) -> String {
        format!("{}.bin", self.key())
    }

    fn fallback(self) -> (&'static str, &'static [u8]) {
        match self {
            Self::Login => (
                "image/webp",
                include_bytes!("cosmic-assets/login-background.webp"),
            ),
            Self::Hero => (
                "image/webp",
                include_bytes!("cosmic-assets/cosmic-hero.webp"),
            ),
            Self::Sidebar => (
                "image/webp",
                include_bytes!("cosmic-assets/cosmic-sidebar.webp"),
            ),
            Self::Footer => (
                "image/webp",
                include_bytes!("cosmic-assets/cosmic-footer.webp"),
            ),
            Self::Logo => ("image/png", include_bytes!("logo.png")),
            Self::Favicon => ("image/x-icon", include_bytes!("favicon.ico")),
        }
    }
}

fn image_type(bytes: &[u8], kind: Artwork) -> Option<&'static str> {
    if bytes.len() >= 45
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && bytes[12..16] == *b"IHDR"
        && bytes[16..20].iter().any(|byte| *byte != 0)
        && bytes[20..24].iter().any(|byte| *byte != 0)
        && bytes.ends_with(b"IEND\xaeB\x60\x82")
    {
        return Some("image/png");
    }
    if bytes.len() >= 12 && bytes.starts_with(b"\xff\xd8\xff") && bytes.ends_with(b"\xff\xd9") {
        return Some("image/jpeg");
    }
    if bytes.len() >= 20
        && bytes.starts_with(b"RIFF")
        && bytes[8..12] == *b"WEBP"
        && u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize == bytes.len() - 8
    {
        return Some("image/webp");
    }
    if matches!(kind, Artwork::Favicon)
        && bytes.len() >= 22
        && bytes.starts_with(b"\0\0\x01\0")
        && bytes[4..6] == [1, 0]
    {
        let size = u32::from_le_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]) as usize;
        let offset = u32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]) as usize;
        if size > 8
            && offset >= 22
            && offset
                .checked_add(size)
                .is_some_and(|end| end <= bytes.len())
        {
            return Some("image/x-icon");
        }
    }
    None
}

fn artwork_error(status: StatusCode, message: &'static str) -> ApiError {
    error(status, message)
}

fn artwork_path(config: &Config, kind: Artwork) -> PathBuf {
    config.theme_dir.join(kind.filename())
}

async fn read_artwork(config: &Config, kind: Artwork) -> Result<Option<Vec<u8>>, ApiError> {
    match tokio::fs::read(artwork_path(config, kind)).await {
        Ok(bytes) => {
            if image_type(&bytes, kind).is_none() {
                tracing::warn!(asset = kind.key(), "Stored artwork is invalid");
                return Err(artwork_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Illustration enregistrée invalide",
                ));
            }
            Ok(Some(bytes))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(artwork_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Impossible de lire l'illustration",
        )),
    }
}

/// Serves a public bundled fallback or an administrator-uploaded image without caching.
pub(crate) async fn serve(
    State(config): State<Shared>,
    Path(kind): Path<String>,
) -> Result<Response, ApiError> {
    let kind = Artwork::parse(&kind)
        .ok_or_else(|| artwork_error(StatusCode::NOT_FOUND, "Illustration inconnue"))?;
    let (mime, bytes) = match read_artwork(&config, kind).await? {
        Some(bytes) => {
            let mime = image_type(&bytes, kind).ok_or_else(|| {
                artwork_error(StatusCode::INTERNAL_SERVER_ERROR, "Illustration invalide")
            })?;
            (mime, bytes)
        }
        None => {
            let (mime, bundled) = kind.fallback();
            (mime, bundled.to_vec())
        }
    };
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(mime)),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        bytes,
    )
        .into_response())
}

/// Reports which image overrides have been persisted, without returning file bytes.
pub(crate) async fn status(State(config): State<Shared>) -> Result<Json<Value>, ApiError> {
    let mut assets = serde_json::Map::new();
    for kind in Artwork::ALL {
        let saved = match tokio::fs::metadata(artwork_path(&config, kind)).await {
            Ok(metadata) => metadata.is_file(),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => {
                return Err(artwork_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Impossible de consulter les illustrations",
                ))
            }
        };
        assets.insert(kind.key().to_owned(), json!(saved));
    }
    Ok(Json(json!({"assets": assets})))
}

/// Validates and atomically persists an uploaded image in the configured Docker volume.
pub(crate) async fn upload(
    State(config): State<Shared>,
    Path(kind): Path<String>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Result<Json<Value>, ApiError> {
    let kind = Artwork::parse(&kind)
        .ok_or_else(|| artwork_error(StatusCode::NOT_FOUND, "Illustration inconnue"))?;
    if bytes.is_empty() || bytes.len() > MAX_ARTWORK_BYTES {
        return Err(artwork_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Image vide ou supérieure à 8 Mio",
        ));
    }
    let mime = image_type(&bytes, kind).ok_or_else(|| {
        artwork_error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Format d'image non pris en charge",
        )
    })?;
    let declared = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if declared != mime && !(mime == "image/x-icon" && declared == "image/vnd.microsoft.icon") {
        return Err(artwork_error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Le format du fichier ne correspond pas à son type",
        ));
    }
    let _guard = config.theme_lock.lock().await;
    tokio::fs::create_dir_all(&config.theme_dir)
        .await
        .map_err(|_| {
            artwork_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Impossible de créer le dossier des thèmes",
            )
        })?;
    let temporary = config.theme_dir.join(format!("{}.pending", kind.key()));
    tokio::fs::write(&temporary, &bytes).await.map_err(|_| {
        artwork_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Impossible d'enregistrer l'illustration",
        )
    })?;
    if tokio::fs::rename(&temporary, artwork_path(&config, kind))
        .await
        .is_err()
    {
        let _ = tokio::fs::remove_file(&temporary).await;
        return Err(artwork_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Impossible de finaliser l'illustration",
        ));
    }
    Ok(Json(json!({"asset": kind.key(), "uploaded": true})))
}

/// Restores the bundled artwork after an explicit authenticated request.
pub(crate) async fn restore(
    State(config): State<Shared>,
    Path(kind): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let kind = Artwork::parse(&kind)
        .ok_or_else(|| artwork_error(StatusCode::NOT_FOUND, "Illustration inconnue"))?;
    let _guard = config.theme_lock.lock().await;
    match tokio::fs::remove_file(artwork_path(&config, kind)).await {
        Ok(()) => (),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => {
            return Err(artwork_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Impossible de restaurer l'illustration",
            ))
        }
    }
    Ok(Json(json!({"asset": kind.key(), "uploaded": false})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unknown_paths_and_spoofed_images() {
        assert!(Artwork::parse("../admin.json").is_none());
        assert!(Artwork::parse("login/other").is_none());
        assert!(image_type(b"<svg onload='alert(1)'/>", Artwork::Logo).is_none());
        assert!(image_type(b"GIF89a", Artwork::Hero).is_none());
        assert!(image_type(b"\0\0\x01\0garbage123", Artwork::Logo).is_none());
        assert!(image_type(b"RIFFxxxxWEBPxxxx", Artwork::Hero).is_none());
    }
}
