use crate::{error, security::crypto, storage::json_file::JsonFile, ApiError, Shared};
use axum::http::StatusCode;
use serde::{de::DeserializeOwned, Serialize};

const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;

pub(crate) async fn bounded_json<T: DeserializeOwned>(
    mut response: reqwest::Response,
    message: &'static str,
) -> Result<T, ApiError> {
    let bad_gateway = || error(StatusCode::BAD_GATEWAY, message);
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| bad_gateway())? {
        if body.len().saturating_add(chunk.len()) > MAX_JSON_BYTES {
            return Err(bad_gateway());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| bad_gateway())
}

pub(crate) struct SettingsFile {
    pub(crate) filename: &'static str,
    pub(crate) purpose: &'static [u8],
}

impl SettingsFile {
    pub(crate) async fn load<T: DeserializeOwned>(
        &self,
        config: &Shared,
    ) -> Result<Option<T>, ApiError> {
        match tokio::fs::read(config.file.with_file_name(self.filename)).await {
            Ok(bytes) => crypto::decrypt_typed(&bytes, token(config)?, self.purpose)
                .map(Some)
                .ok_or_else(settings_error),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(settings_error()),
        }
    }

    pub(crate) async fn save<T: Serialize>(
        &self,
        config: &Shared,
        value: &T,
    ) -> Result<(), ApiError> {
        let bytes = crypto::encrypt_typed(value, token(config)?, self.purpose)
            .map_err(|_| settings_error())?;
        let path = config.file.with_file_name(self.filename);
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|_| settings_error())?;
        }
        JsonFile::<()>::new(path)
            .save_bytes(&bytes)
            .await
            .map_err(|_| settings_error())
    }
}

fn token(config: &Shared) -> Result<&str, ApiError> {
    config.access_token.as_deref().ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Code administrateur absent",
        )
    })
}

fn settings_error() -> ApiError {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Configuration de l’intégration indisponible",
    )
}
