//! Owner-controlled encrypted Home Assistant connection, disabled by default.
use super::*;
use crate::{security::crypto, storage::json_file::JsonFile};
use serde::Serialize;
use tokio::{io::AsyncReadExt, sync::Semaphore};

#[path = "execution.rs"]
mod execution;
pub(crate) use execution::{execute, prepare};

const PURPOSE: &[u8] = b"home-assistant-settings-v1";
const MAX_FILE_BYTES: u64 = 16 * 1024;
const INITIAL_REVISION: &str = "00000000000000000000000000000000";

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Connection {
    url: String,
    token: String,
}

impl Connection {
    fn request(&self) -> ProbeRequest {
        ProbeRequest {
            confirm: true,
            url: self.url.clone(),
            token: self.token.clone(),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    revision: String,
    connection: Option<Connection>,
    #[serde(default)]
    allowed_lights: Vec<String>,
    #[serde(default, skip_serializing)]
    execution_enabled: bool,
}

impl Default for Stored {
    fn default() -> Self {
        Self {
            revision: INITIAL_REVISION.into(),
            connection: None,
            allowed_lights: Vec::new(),
            execution_enabled: false,
        }
    }
}

impl Stored {
    fn public(&self) -> Value {
        json!({
            "configured":self.connection.is_some(),
            "url":self.connection.as_ref().map(|connection| &connection.url),
            "revision":self.revision,"readOnly":!self.execution_enabled,"commandsEnabled":self.execution_enabled,
            "entityAccessVerified":false,"allowedLights":self.allowed_lights,
            "commandPreviewAvailable":self.connection.is_some() && !self.allowed_lights.is_empty()
        })
    }

    fn valid(&self, policy: NetworkPolicy) -> bool {
        self.revision.len() == 32
            && self
                .revision
                .bytes()
                .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
            && commands::valid_allowlist(&self.allowed_lights)
            && (self.connection.is_some() || self.allowed_lights.is_empty())
            && (!self.execution_enabled || !self.allowed_lights.is_empty())
            && self
                .connection
                .as_ref()
                .is_none_or(|connection| valid(&connection.request(), policy))
    }
}

/// Keeps one encrypted connection and serializes owner updates without holding a network lock.
pub(crate) struct HomeState {
    file: PathBuf,
    stored: RwLock<Stored>,
    slot: Semaphore,
    ticket: tokio::sync::Mutex<Option<execution::Ticket>>,
}

impl HomeState {
    /// Initializes a disabled integration, without I/O.
    pub(crate) fn new(file: PathBuf) -> Self {
        Self {
            file,
            stored: RwLock::new(Stored::default()),
            slot: Semaphore::new(1),
            ticket: tokio::sync::Mutex::new(None),
        }
    }

    /// Loads only authenticated, bounded settings; invalid configuration fails closed.
    pub(crate) async fn load(&self, token: &str) -> std::io::Result<()> {
        let file = match tokio::fs::File::open(&self.file).await {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let invalid = || std::io::Error::other("Invalid Home Assistant settings");
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .await?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(invalid());
        }
        let mut stored = crypto::decrypt_typed::<Stored>(&bytes, token, PURPOSE)
            .filter(|stored| stored.valid(NetworkPolicy::Production))
            .ok_or_else(invalid)?;
        // Legacy persisted opt-ins must never resurrect after a restart or failed revocation.
        stored.execution_enabled = false;
        *self.stored.write().await = stored;
        Ok(())
    }

    async fn persist(&self, candidate: &Stored, token: &str) -> Result<(), ApiError> {
        let encrypted =
            crypto::encrypt_typed(candidate, token, PURPOSE).map_err(|_| unavailable())?;
        JsonFile::<()>::new(self.file.clone())
            .save_bytes(&encrypted)
            .await
            .map_err(|_| unavailable())
    }
}

/// Exact revision and explicit replacement or disable; no arbitrary operation fields.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Edit {
    confirm: bool,
    revision: String,
    change: Change,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
enum Change {
    Replace {
        url: String,
        token: String,
    },
    Disable,
    AllowLights {
        #[serde(rename = "entityIds")]
        entity_ids: Vec<String>,
    },
    Execution {
        enabled: bool,
    },
}

/// Returns configuration metadata only, without contacting Home Assistant.
pub(crate) async fn status(State(c): State<Shared>) -> Json<Value> {
    Json(c.gateway.home_assistant.stored.read().await.public())
}

async fn require_session(c: &Shared, headers: &HeaderMap) -> Result<(), ApiError> {
    if !c
        .admin
        .read()
        .await
        .as_ref()
        .is_some_and(|admin| crate::security::session::session_ok(headers, c, admin))
    {
        return Err(error(
            StatusCode::UNAUTHORIZED,
            "Connexion administrateur requise",
        ));
    }
    Ok(())
}

/// Verifies a replacement with GET only, then atomically persists it; disable needs no network.
pub(crate) async fn save(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<Edit>,
) -> Result<Json<Value>, ApiError> {
    if !input.confirm {
        return Err(error(StatusCode::BAD_REQUEST, "Confirmation requise"));
    }
    let home = &c.gateway.home_assistant;
    let _permit = home
        .slot
        .try_acquire()
        .map_err(|_| error(StatusCode::CONFLICT, "Opération Home Assistant en cours"))?;
    require_session(&c, &headers).await?;
    let current = home.stored.read().await.clone();
    if current.revision != input.revision {
        return Err(error(
            StatusCode::CONFLICT,
            "Configuration Home Assistant modifiée",
        ));
    }
    let (connection, allowed_lights, execution_enabled) = match input.change {
        Change::Replace { url, token } => {
            let connection = Connection { url, token };
            probe(&connection.request(), c.network_policy).await?;
            (Some(connection), Vec::new(), false)
        }
        Change::Disable => (None, Vec::new(), false),
        Change::AllowLights { entity_ids } => {
            if !commands::valid_allowlist(&entity_ids) {
                return Err(error(
                    StatusCode::BAD_REQUEST,
                    "Liste d'éclairages invalide",
                ));
            }
            let connection = current.connection.ok_or_else(unavailable)?;
            if !entity_ids.is_empty() {
                let body = read(&connection.request(), c.network_policy, Read::Entities).await?;
                for id in &entity_ids {
                    commands::current_state(&body, id)?;
                }
            }
            (Some(connection), entity_ids, false)
        }
        Change::Execution { enabled } => {
            if enabled && (current.connection.is_none() || current.allowed_lights.is_empty()) {
                return Err(error(StatusCode::FORBIDDEN, "Aucun éclairage autorisé"));
            }
            (current.connection, current.allowed_lights, enabled)
        }
    };
    require_session(&c, &headers).await?;
    let token = c.access_token.as_deref().ok_or_else(unavailable)?;
    let mut revision = [0u8; 16];
    OsRng.fill_bytes(&mut revision);
    let candidate = Stored {
        revision: crypto::lower_hex(&revision),
        connection,
        allowed_lights,
        execution_enabled,
    };
    *home.ticket.lock().await = None;
    let mut stored = home.stored.write().await;
    // A canceled write or failed directory sync must not retain older permissions.
    *stored = Stored::default();
    home.persist(&candidate, token).await?;
    let result = candidate.public();
    *stored = candidate;
    Ok(Json(result))
}

/// Explicit, revision-bound catalogue read; no persistent state or assistant disclosure.
pub(crate) async fn entities(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<catalogue::Request>,
) -> Result<Json<Value>, ApiError> {
    if !input.confirm || input.offset > catalogue::MAX_ENTITIES {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Consultation Home Assistant invalide",
        ));
    }
    let home = &c.gateway.home_assistant;
    let _permit = home
        .slot
        .try_acquire()
        .map_err(|_| error(StatusCode::CONFLICT, "Opération Home Assistant en cours"))?;
    require_session(&c, &headers).await?;
    let connection = {
        let current = home.stored.read().await;
        if current.revision != input.revision {
            return Err(error(
                StatusCode::CONFLICT,
                "Configuration Home Assistant modifiée",
            ));
        }
        current.connection.clone().ok_or_else(unavailable)?
    };
    let body = read(&connection.request(), c.network_policy, Read::Entities).await?;
    require_session(&c, &headers).await?;
    catalogue::project(body, input.offset).map(Json)
}

/// Previews an exact allowed light action against fresh state; never dispatches a service.
pub(crate) async fn preview(
    State(c): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<commands::Request>,
) -> Result<Json<Value>, ApiError> {
    let home = &c.gateway.home_assistant;
    let _permit = home
        .slot
        .try_acquire()
        .map_err(|_| error(StatusCode::CONFLICT, "Opération Home Assistant en cours"))?;
    require_session(&c, &headers).await?;
    let connection = {
        let current = home.stored.read().await;
        if current.revision != input.revision {
            return Err(error(
                StatusCode::CONFLICT,
                "Configuration Home Assistant modifiée",
            ));
        }
        input.authorize(&current.allowed_lights)?;
        current.connection.clone().ok_or_else(unavailable)?
    };
    let body = read(&connection.request(), c.network_policy, Read::Entities).await?;
    require_session(&c, &headers).await?;
    input.preview(&body).map(Json)
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
