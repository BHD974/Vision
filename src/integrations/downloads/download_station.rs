use super::remote::{bounded_json, SettingsFile};
use crate::{error, safe_client_with_policy, ApiError, Shared};
use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};

#[path = "download_station/capacity.rs"]
mod capacity;
/// Independent DSM persistence contract for Recovery.
#[cfg(target_os = "linux")]
pub(crate) use capacity::DsmConnection;
pub(crate) use capacity::{scheduled_capacity, DSM_SETTINGS};
#[path = "download_station/health.rs"]
pub(crate) mod health;

const SETTINGS: SettingsFile = SettingsFile {
    filename: "download-station.enc",
    purpose: b"download-station-settings",
};
#[path = "download_station/request.rs"]
mod request;
use request::request;

const INFO: &str = "/webapi/query.cgi";

#[derive(Deserialize)]
struct ApiInfo {
    path: String,
    #[serde(rename = "minVersion")]
    min: u32,
    #[serde(rename = "maxVersion")]
    max: u32,
}

fn endpoint(info: &ApiInfo, preferred: u32) -> Result<(String, String), ApiError> {
    if info.min == 0
        || info.min > info.max
        || info.min > preferred
        || !info.path.ends_with(".cgi")
        || !info.path.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
        })
    {
        return Err(error(StatusCode::BAD_GATEWAY, "API DSM incompatible"));
    }
    Ok((
        format!("/webapi/{}", info.path),
        preferred.min(info.max).to_string(),
    ))
}
#[path = "download_station/control.rs"]
mod control;
#[path = "download_station/pagination.rs"]
mod pagination;

#[derive(Deserialize, Serialize, PartialEq)]
struct Settings {
    url: String,
    username: String,
    password: String,
    destinations: Vec<String>,
}

#[derive(Deserialize)]
struct AddLink {
    url: String,
    destination: String,
}

#[derive(Deserialize)]
struct Envelope<T> {
    success: bool,
    data: Option<T>,
    error: Option<DsmError>,
}

#[derive(Deserialize)]
struct DsmError {
    code: u64,
}

#[derive(Deserialize)]
struct Login {
    sid: String,
}

#[derive(Deserialize)]
struct TaskPage {
    offset: Option<usize>,
    total: usize,
    tasks: Vec<Task>,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Task {
    #[serde(skip_serializing)]
    id: Option<String>,
    #[serde(skip_deserializing, rename = "taskRef")]
    reference: Option<String>,
    title: String,
    status: String,
    #[serde(default)]
    status_extra: Option<StatusExtra>,
    #[serde(skip_deserializing, rename = "reviewRequired")]
    review_required: bool,
    size: Value,
    #[serde(default)]
    additional: Option<Additional>,
}

#[path = "download_station/failure.rs"]
mod failure;
use failure::StatusExtra;

#[derive(Deserialize, Serialize)]
struct Additional {
    transfer: Option<Transfer>,
}

#[derive(Deserialize, Serialize)]
struct Transfer {
    size_downloaded: Option<Value>,
    speed_download: Option<Value>,
    speed_upload: Option<Value>,
}

pub(crate) fn routes() -> Router<Shared> {
    Router::new()
        .merge(capacity::settings_routes())
        .merge(super::nas_monitor::routes())
        .route("/api/storage/dsm/capacity", post(capacity::read))
        .route("/api/settings/download-station", get(status).post(save))
        .route("/api/settings/download-station/test", post(test))
        .route("/api/downloads/direct", post(add))
        .route("/api/downloads/station/preview", post(control::preview))
        .route("/api/downloads/station/confirm", post(control::confirm))
}

fn invalid(message: &'static str) -> ApiError {
    error(StatusCode::BAD_REQUEST, message)
}

fn valid_destination(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|part| !matches!(part.trim(), "" | "." | ".."))
}

fn validate_connection(settings: &Settings) -> Result<(), ApiError> {
    if settings.url.len() > 2048
        || settings.username.trim().is_empty()
        || settings.username.len() > 256
        || settings.password.is_empty()
        || settings.password.len() > 1024
    {
        return Err(invalid("Renseigne la connexion DSM"));
    }
    Ok(())
}

fn validate(settings: &Settings) -> Result<(), ApiError> {
    validate_connection(settings)?;
    if settings.destinations.is_empty()
        || settings.destinations.len() > 50
        || !settings
            .destinations
            .iter()
            .all(|path| valid_destination(path))
    {
        return Err(invalid(
            "Renseigne la connexion et les dossiers partagés DSM",
        ));
    }
    Ok(())
}

struct Session {
    client: reqwest::Client,
    base: String,
    sid: String,
    auth: (String, String),
    task_api: (String, String),
}

impl Session {
    async fn connect(config: &Shared, settings: &Settings) -> Result<Self, ApiError> {
        Self::open(config, settings, request::Service::Downloads)
            .await
            .map_err(|failure| failure.error)
    }

    async fn task<T: DeserializeOwned>(
        &self,
        method: &str,
        extra: &[(&str, &str)],
    ) -> Result<Option<T>, ApiError> {
        let mut args = vec![
            ("api", "SYNO.DownloadStation.Task"),
            ("version", self.task_api.1.as_str()),
            ("method", method),
            ("_sid", self.sid.as_str()),
        ];
        args.extend_from_slice(extra);
        request(
            self.client
                .post(format!("{}{}", self.base, self.task_api.0)),
            &args,
        )
        .await
    }

    async fn logout(self) {
        let _ = self.end(request::Service::Downloads).await;
    }
}

async fn probe(config: &Shared, settings: &Settings) -> Result<TaskPage, ApiError> {
    let session = Session::connect(config, settings).await?;
    let result = pagination::page(&session, 0, 1).await;
    session.logout().await;
    result
}

#[derive(Serialize)]
pub(crate) struct Snapshot {
    state: &'static str,
    items: Vec<Task>,
    destinations: Vec<String>,
}

pub(crate) async fn snapshot(config: &Shared) -> Snapshot {
    let settings = match SETTINGS.load::<Settings>(config).await {
        Ok(Some(settings)) => settings,
        result => {
            return Snapshot {
                state: if result.is_err() {
                    "unavailable"
                } else {
                    "unconfigured"
                },
                items: Vec::new(),
                destinations: Vec::new(),
            };
        }
    };
    let (state, mut items) = match Session::connect(config, &settings).await {
        Ok(session) => {
            let result = pagination::collect(&session).await;
            session.logout().await;
            result
        }
        Err(_) => ("unavailable", Vec::new()),
    };
    if state == "ok" {
        let reviews = crate::gateway::task_confirmation::unresolved(config).await;
        for task in &mut items {
            task.reference = control::reference(&settings, task);
            if let (Ok(keys), Some(key)) = (&reviews, &task.reference) {
                task.review_required = keys.contains(key);
            }
        }
    }
    Snapshot {
        state,
        items,
        destinations: settings.destinations,
    }
}

async fn status(State(config): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = SETTINGS.load::<Settings>(&config).await?;
    Ok(Json(json!({
        "configured":settings.is_some(),
        "url":settings.as_ref().map(|settings| &settings.url),
        "destinations":settings.as_ref().map(|settings| &settings.destinations)
    })))
}

async fn test(
    State(config): State<Shared>,
    Json(settings): Json<Settings>,
) -> Result<Json<Value>, ApiError> {
    let page = probe(&config, &settings).await?;
    Ok(Json(json!({"ok":true,"count":page.total})))
}

async fn save(
    State(config): State<Shared>,
    Json(mut settings): Json<Settings>,
) -> Result<Json<Value>, ApiError> {
    settings.url = settings.url.trim().to_owned();
    probe(&config, &settings).await?;
    SETTINGS.save(&config, &settings).await?;
    Ok(Json(json!({"saved":true})))
}

async fn add(
    State(config): State<Shared>,
    Json(input): Json<AddLink>,
) -> Result<Json<Value>, ApiError> {
    let Some(settings) = SETTINGS.load::<Settings>(&config).await? else {
        return Err(invalid("Download Station non configuré"));
    };
    let link = input.url.trim();
    let valid_url = url::Url::parse(link).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
    });
    if !valid_url || link.len() > 8192 || link.contains(',') {
        return Err(invalid("Renseigne un seul lien HTTP ou HTTPS valide"));
    }
    if !settings.destinations.contains(&input.destination) {
        return Err(invalid("Choisis un dossier configuré dans Vision"));
    }
    let session = Session::connect(&config, &settings).await?;
    let result: Result<Option<Value>, ApiError> = session
        .task(
            "create",
            &[("uri", link), ("destination", &input.destination)],
        )
        .await;
    session.logout().await;
    result?;
    Ok(Json(json!({"created":true})))
}

#[cfg(test)]
#[path = "download_station/tests.rs"]
mod tests;
