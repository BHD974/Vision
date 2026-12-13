//! Read-only provider configuration, encrypted and disabled by default.
use super::*;
use std::io;

const PURPOSE: &[u8] = b"web-intelligence-settings";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct WebSettings {
    wikipedia_enabled: bool,
    wikidata_enabled: bool,
    tmdb_enabled: bool,
    tvdb_enabled: bool,
    tmdb_token: Option<String>,
    tvdb_key: Option<String>,
    tvdb_pin: Option<String>,
}

#[derive(Clone, Copy)]
pub(crate) enum Provider {
    Wikipedia,
    Wikidata,
}

#[derive(Clone)]
pub(crate) struct TvdbCredentials {
    pub(crate) key: String,
    pub(crate) pin: Option<String>,
}

pub(crate) struct WebState {
    settings: RwLock<WebSettings>,
    file: PathBuf,
    update_lock: Mutex<()>,
}

impl WebState {
    pub(crate) fn new(file: PathBuf) -> Self {
        Self {
            settings: RwLock::new(WebSettings::default()),
            file,
            update_lock: Mutex::new(()),
        }
    }

    /// Missing configuration is safe. Corrupted configuration prevents startup.
    pub(crate) async fn load(&self, token: &str) -> io::Result<()> {
        let data = match tokio::fs::read(&self.file).await {
            Ok(data) => data,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let settings = crate::security::crypto::decrypt_typed::<WebSettings>(&data, token, PURPOSE)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid Web Intelligence configuration",
                )
            })?;
        *self.settings.write().await = settings;
        Ok(())
    }

    pub(crate) async fn tmdb_token(&self) -> Option<String> {
        let config = self.settings.read().await;
        config
            .tmdb_enabled
            .then(|| config.tmdb_token.clone())
            .flatten()
    }

    pub(crate) async fn tvdb_credentials(&self) -> Option<TvdbCredentials> {
        let config = self.settings.read().await;
        if !config.tvdb_enabled {
            return None;
        }
        Some(TvdbCredentials {
            key: config.tvdb_key.clone()?,
            pin: config.tvdb_pin.clone(),
        })
    }

    pub(crate) async fn enabled(&self, provider: Provider) -> bool {
        let settings = self.settings.read().await;
        match provider {
            Provider::Wikipedia => settings.wikipedia_enabled,
            Provider::Wikidata => settings.wikidata_enabled,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SaveSettings {
    wikipedia_enabled: Option<bool>,
    wikidata_enabled: Option<bool>,
    tmdb_enabled: Option<bool>,
    tvdb_enabled: Option<bool>,
    tmdb_token: Option<String>,
    tvdb_key: Option<String>,
    tvdb_pin: Option<String>,
    #[serde(default)]
    clear_tmdb_token: bool,
    #[serde(default)]
    clear_tvdb_key: bool,
    #[serde(default)]
    clear_tvdb_pin: bool,
}

fn validated_secret(value: Option<String>, max: usize) -> Result<Option<String>, ()> {
    value
        .map(|value| {
            let value = value.trim();
            if value.is_empty()
                || value.len() > max
                || value.chars().any(char::is_whitespace)
                || value.chars().any(char::is_control)
            {
                return Err(());
            }
            Ok(value.to_owned())
        })
        .transpose()
}

impl WebSettings {
    fn apply(&mut self, input: SaveSettings) -> Result<(), ()> {
        let tmdb = validated_secret(input.tmdb_token, 2048)?;
        let tvdb = validated_secret(input.tvdb_key, 512)?;
        let pin = validated_secret(input.tvdb_pin, 256)?;
        if (input.clear_tmdb_token && tmdb.is_some())
            || (input.clear_tvdb_key && tvdb.is_some())
            || (input.clear_tvdb_pin && pin.is_some())
        {
            return Err(());
        }
        if input.clear_tmdb_token {
            self.tmdb_token = None;
        }
        if input.clear_tvdb_key {
            self.tvdb_key = None;
        }
        if input.clear_tvdb_pin {
            self.tvdb_pin = None;
        }
        if let Some(value) = tmdb {
            self.tmdb_token = Some(value);
        }
        if let Some(value) = tvdb {
            self.tvdb_key = Some(value);
        }
        if let Some(value) = pin {
            self.tvdb_pin = Some(value);
        }
        if let Some(value) = input.wikipedia_enabled {
            self.wikipedia_enabled = value;
        }
        if let Some(value) = input.wikidata_enabled {
            self.wikidata_enabled = value;
        }
        if let Some(value) = input.tmdb_enabled {
            self.tmdb_enabled = value;
        }
        if let Some(value) = input.tvdb_enabled {
            self.tvdb_enabled = value;
        }
        if (self.tmdb_enabled && self.tmdb_token.is_none())
            || (self.tvdb_enabled && self.tvdb_key.is_none())
        {
            return Err(());
        }
        Ok(())
    }

    fn public(&self) -> Value {
        json!({
            "wikipediaEnabled":self.wikipedia_enabled,
            "wikidataEnabled":self.wikidata_enabled,
            "tmdbEnabled":self.tmdb_enabled,
            "tvdbEnabled":self.tvdb_enabled,
            "tmdbConfigured":self.tmdb_token.is_some(),
            "tvdbConfigured":self.tvdb_key.is_some(),
            "tvdbPinConfigured":self.tvdb_pin.is_some()
        })
    }
}

/// Administrator session only; never returns API credentials.
pub(crate) async fn status(State(c): State<Shared>) -> Json<Value> {
    Json(c.gateway.web.settings.read().await.public())
}

/// Persist authenticated encryption before making the candidate active.
pub(crate) async fn save(
    State(c): State<Shared>,
    Json(input): Json<SaveSettings>,
) -> Result<Json<Value>, ApiError> {
    let web = &c.gateway.web;
    let _guard = web.update_lock.lock().await;
    let mut settings = web.settings.read().await.clone();
    settings.apply(input).map_err(|_| {
        error(
            StatusCode::BAD_REQUEST,
            "Configuration Web Intelligence invalide",
        )
    })?;
    let token = c.access_token.as_deref().ok_or_else(|| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Clé de chiffrement indisponible",
        )
    })?;
    let encrypted = crate::security::crypto::encrypt_typed(&settings, token, PURPOSE)
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Chiffrement impossible"))?;
    crate::storage::json_file::JsonFile::<()>::new(web.file.clone())
        .save_bytes(&encrypted)
        .await
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Enregistrement impossible",
            )
        })?;
    let response = settings.public();
    *web.settings.write().await = settings;
    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_by_default_and_credentials_never_leak() {
        let mut settings = WebSettings::default();
        assert_eq!(settings.public()["wikipediaEnabled"], false);
        assert!(settings
            .apply(serde_json::from_value(json!({"tmdbEnabled":true})).unwrap())
            .is_err());
        settings
            .apply(
                serde_json::from_value(json!({
                    "tmdbToken":"SECRET_TOKEN",
                    "tmdbEnabled":true,
                    "tvdbKey":"SECRET_KEY",
                    "tvdbPin":"SECRET_PIN",
                    "tvdbEnabled":true,
                    "wikipediaEnabled":true
                }))
                .unwrap(),
            )
            .unwrap();
        let visible = settings.public().to_string();
        assert!(!visible.contains("SECRET"));
        assert_eq!(settings.public()["tmdbConfigured"], true);
        let token = "admin-password-long-enough";
        let encrypted = crate::security::crypto::encrypt_typed(&settings, token, PURPOSE).unwrap();
        assert!(!String::from_utf8_lossy(&encrypted).contains("SECRET"));
        let restored: WebSettings =
            crate::security::crypto::decrypt_typed(&encrypted, token, PURPOSE).unwrap();
        assert!(restored.tvdb_enabled);
        assert!(crate::security::crypto::decrypt_typed::<WebSettings>(
            &encrypted,
            "incorrect",
            PURPOSE
        )
        .is_none());
    }

    #[test]
    fn rejects_bad_secret_or_ambiguous_clear_and_preserves_old_values() {
        let mut settings = WebSettings::default();
        assert!(settings
            .apply(
                serde_json::from_value(json!({
                    "tmdbToken":"has whitespace"
                }))
                .unwrap()
            )
            .is_err());
        assert!(settings
            .apply(
                serde_json::from_value(json!({
                    "tmdbToken":"ABC", "clearTmdbToken":true
                }))
                .unwrap()
            )
            .is_err());
        assert!(settings.tmdb_token.is_none());
    }
}
