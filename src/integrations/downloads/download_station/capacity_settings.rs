//! Separate encrypted DSM File Station connection; no Download Station grant.
use super::*;

/// Storage identity shared with isolated Recovery.
pub(crate) const DSM_SETTINGS: SettingsFile = SettingsFile {
    filename: "sentinel-dsm.enc",
    purpose: b"sentinel-dsm-settings",
};

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
/// Strict persisted schema for independent DSM access.
pub(crate) struct Connection {
    url: String,
    username: String,
    password: String,
}

impl Connection {
    fn session_settings(&self) -> Settings {
        Settings {
            url: self.url.trim().to_owned(),
            username: self.username.clone(),
            password: self.password.clone(),
            destinations: Vec::new(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Consent {
    consent: bool,
}

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/settings/nas/dsm", get(status).post(save))
        .route("/api/settings/nas/dsm/test", post(test))
        .route("/api/storage/dsm/configured-capacity", post(read))
}

async fn status(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    let saved = DSM_SETTINGS.load::<Connection>(&c).await?;
    Ok(Json(json!({
        "configured":saved.is_some(),"url":saved.as_ref().map(|s| &s.url),
        "readOnly":true,"connectionVerified":false
    })))
}

async fn run(
    c: Shared,
    input: Option<Connection>,
    persist: bool,
    expected: Option<(u64, String)>,
) -> Result<Json<Value>, ApiError> {
    let permit = c
        .dsm_capacity_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| error(StatusCode::CONFLICT, "Lecture DSM déjà en cours"))?;
    tokio::spawn(async move {
        let _permit = permit;
        let supplied = input.is_some();
        let Some(mut connection) = (match input {
            Some(value) => Some(value),
            None => DSM_SETTINGS.load::<Connection>(&c).await?,
        }) else {
            return Ok(Json(json!({"state":"notConfigured"})));
        };
        connection.url = connection.url.trim().to_owned();
        let settings = connection.session_settings();
        validate_connection(&settings)?;
        if let Some((revision, expected)) = expected {
            if !crate::downloads::nas_monitor::admitted(&c, &DSM_SETTINGS, revision, &expected)
                .await?
            {
                return Ok(Json(json!({"state":"changed"})));
            }
        }
        let report = measure(&c, &settings).await.unwrap_or_else(Report::from);
        if !supplied && DSM_SETTINGS.load::<Connection>(&c).await?.as_ref() != Some(&connection) {
            return Ok(Json(json!({"state":"changed"})));
        }
        let verified = matches!(report, Report::Measured { .. });
        if persist && verified {
            DSM_SETTINGS.save(&c, &connection).await?;
        }
        let mut result = json!(report);
        result["connectionVerified"] = json!(verified);
        result["saved"] = json!(persist && verified);
        Ok(Json(result))
    })
    .await
    .map_err(|_| error(StatusCode::BAD_GATEWAY, "Lecture DSM interrompue"))?
}

async fn test(
    State(c): State<Shared>,
    Json(input): Json<Connection>,
) -> Result<Json<Value>, ApiError> {
    run(c, Some(input), false, None).await
}

async fn save(
    State(c): State<Shared>,
    Json(input): Json<Connection>,
) -> Result<Json<Value>, ApiError> {
    run(c, Some(input), true, None).await
}

async fn read(
    State(c): State<Shared>,
    Json(input): Json<Consent>,
) -> Result<Json<Value>, ApiError> {
    if !input.consent {
        return Err(invalid("Accord de lecture DSM requis"));
    }
    run(c, None, false, None).await
}

/// Reads only the connection bound to the explicit monitoring plan.
pub(crate) async fn scheduled_capacity(
    c: Shared,
    revision: u64,
    binding: String,
) -> Result<Json<Value>, ApiError> {
    run(c, None, false, Some((revision, binding))).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router_tests::test_state;

    #[tokio::test]
    async fn dedicated_dsm_credentials_are_independent_and_not_echoed() {
        let dir = std::env::temp_dir().join(format!("sentinel-dsm-{}", std::process::id()));
        let c = test_state(&dir);
        let denied = read(State(c.clone()), Json(Consent { consent: false })).await;
        assert!(denied.is_err());
        let connection = Connection {
            url: "http://127.0.0.1:5000".into(),
            username: "fixture-user".into(),
            password: "fixture-password".into(),
        };
        let settings = connection.session_settings();
        assert!(validate_connection(&settings).is_ok());
        assert!(validate(&settings).is_err());
        DSM_SETTINGS.save(&c, &connection).await.unwrap();
        assert!(SETTINGS.load::<Settings>(&c).await.unwrap().is_none());
        let report = status(State(c.clone())).await.unwrap().0;
        assert_eq!(report["configured"], true);
        assert_eq!(report["connectionVerified"], false);
        assert!(!report.to_string().contains("fixture-password"));
        assert!(!report.to_string().contains("fixture-user"));
        let bytes = tokio::fs::read(dir.join(DSM_SETTINGS.filename))
            .await
            .unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("fixture-password"));
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
