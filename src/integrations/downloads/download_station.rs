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
const PAGE_LIMIT: usize = 500;

#[derive(Deserialize, Serialize)]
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
    total: usize,
    tasks: Vec<Task>,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct Task {
    title: String,
    status: String,
    size: Value,
    #[serde(default)]
    additional: Option<Additional>,
}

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
        .route("/api/settings/download-station", get(status).post(save))
        .route("/api/settings/download-station/test", post(test))
        .route("/api/downloads/direct", post(add))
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

fn validate(settings: &Settings) -> Result<(), ApiError> {
    if settings.url.len() > 2048
        || settings.username.trim().is_empty()
        || settings.username.len() > 256
        || settings.password.is_empty()
        || settings.password.len() > 1024
        || settings.destinations.is_empty()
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
        validate(settings)?;
        let url = settings.url.trim();
        // Keep the shared SSRF protection, but report a DSM-specific failure.
        let client = safe_client_with_policy(url, config.network_policy)
            .await
            .map_err(|_| {
                error(
                    StatusCode::BAD_REQUEST,
                    "Adresse DSM interdite ou inaccessible",
                )
            })?;
        let base = url.trim_end_matches('/').to_owned();
        let apis: std::collections::HashMap<String, ApiInfo> = request(
            client.post(format!("{base}{INFO}")),
            &[
                ("api", "SYNO.API.Info"),
                ("version", "1"),
                ("method", "query"),
                ("query", "SYNO.API.Auth,SYNO.DownloadStation.Task"),
            ],
        )
        .await?
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Découverte API DSM absente"))?;
        let lookup = |name: &str, version| {
            endpoint(
                apis.get(name)
                    .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "API DSM absente"))?,
                version,
            )
        };
        // DSM 7 uses Auth v6 on entry.cgi; v2 may respond with method-not-found (103).
        // Select the highest supported version up to the officially documented v6.
        let auth = lookup("SYNO.API.Auth", 6)?;
        let task_api = lookup("SYNO.DownloadStation.Task", 3)?;
        let login: Login = request(
            client.post(format!("{base}{}", auth.0)),
            &[
                ("api", "SYNO.API.Auth"),
                ("version", auth.1.as_str()),
                ("method", "login"),
                ("account", &settings.username),
                ("passwd", &settings.password),
                ("session", "DownloadStation"),
                ("format", "sid"),
            ],
        )
        .await?
        .filter(|login: &Login| !login.sid.is_empty())
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Session DSM absente"))?;
        Ok(Self {
            client,
            base,
            sid: login.sid,
            auth,
            task_api,
        })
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
        let _: Result<Option<Value>, ApiError> = request(
            self.client.post(format!("{}{}", self.base, self.auth.0)),
            &[
                ("api", "SYNO.API.Auth"),
                ("version", self.auth.1.as_str()),
                ("method", "logout"),
                ("session", "DownloadStation"),
                ("_sid", &self.sid),
            ],
        )
        .await;
    }
}

async fn read_page(
    config: &Shared,
    settings: &Settings,
    limit: usize,
) -> Result<TaskPage, ApiError> {
    let session = Session::connect(config, settings).await?;
    let result = session
        .task(
            "list",
            &[("limit", &limit.to_string()), ("additional", "transfer")],
        )
        .await;
    session.logout().await;
    result?.ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Liste Download Station absente"))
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
    let (state, items) = match read_page(config, &settings, PAGE_LIMIT).await {
        Ok(page) if page.total > page.tasks.len() => ("partial", page.tasks),
        Ok(page) => ("ok", page.tasks),
        Err(_) => ("unavailable", Vec::new()),
    };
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
    let page = read_page(&config, &settings, 1).await?;
    Ok(Json(json!({"ok":true,"count":page.total})))
}

async fn save(
    State(config): State<Shared>,
    Json(mut settings): Json<Settings>,
) -> Result<Json<Value>, ApiError> {
    settings.url = settings.url.trim().to_owned();
    read_page(&config, &settings, 1).await?;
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
