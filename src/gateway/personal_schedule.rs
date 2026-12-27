//! Administrator-only cadence and budget for the personal history worker.
use super::*;
use crate::storage::json_file::JsonFile;

const MIN_SECONDS: u64 = 60;
const MAX_SECONDS: u64 = 86_400;
const MAX_PAGES: u64 = 4;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Schedule {
    pub(crate) enabled: bool,
    pub(crate) interval_seconds: u64,
    pub(crate) pages: u64,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_seconds: MIN_SECONDS,
            pages: MAX_PAGES,
        }
    }
}

impl Schedule {
    fn validate(self) -> Result<Self, ApiError> {
        if (MIN_SECONDS..=MAX_SECONDS).contains(&self.interval_seconds)
            && (1..=MAX_PAGES).contains(&self.pages)
        {
            Ok(self)
        } else {
            Err(error(StatusCode::BAD_REQUEST, "Planification invalide"))
        }
    }
}

fn file(c: &Shared) -> JsonFile<Schedule> {
    JsonFile::new(c.gateway.file.with_file_name("personal-schedule.json"))
}

fn unavailable(_: std::io::Error) -> ApiError {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Planification personnelle indisponible",
    )
}

/// Reads the schedule without accessing any personal observations.
pub(crate) async fn load(c: &Shared) -> Result<Schedule, ApiError> {
    file(c)
        .load_or_default()
        .await
        .map_err(unavailable)?
        .validate()
}

/// Returns the effective local configuration to the administrator.
pub(crate) async fn status(State(c): State<Shared>) -> Result<Json<Schedule>, ApiError> {
    Ok(Json(load(&c).await?))
}

/// Updates future runs independently of identity and retention.
pub(crate) async fn save(
    State(c): State<Shared>,
    Json(input): Json<Schedule>,
) -> Result<Json<Schedule>, ApiError> {
    let schedule = input.validate()?;
    let _guard = c.gateway.history_lock.lock().await;
    file(&c).save(&schedule).await.map_err(unavailable)?;
    Ok(Json(schedule))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn schedule_is_durable_validated_and_independent_of_identity() {
        let dir = std::env::temp_dir().join(format!("personal-plan-{}", std::process::id()));
        tokio::fs::create_dir(&dir).await.unwrap();
        let c = crate::router_tests::test_state(&dir);
        let plan = load(&c).await.unwrap();
        assert!(plan.enabled);
        assert_eq!((plan.interval_seconds, plan.pages), (60, 4));
        for (interval_seconds, pages) in [(59, 1), (86_401, 2), (60, 0), (60, 5)] {
            let bad = Schedule {
                interval_seconds,
                pages,
                ..plan
            };
            assert!(save(State(c.clone()), Json(bad)).await.is_err());
        }
        let paused = Schedule {
            enabled: false,
            pages: 2,
            interval_seconds: 900,
        };
        let _ = save(State(c.clone()), Json(paused)).await.unwrap();
        let restarted = crate::router_tests::test_state(&dir);
        let current = load(&restarted).await.unwrap();
        assert!(!current.enabled);
        assert_eq!((current.interval_seconds, current.pages), (900, 2));
        let path = dir.join("personal-schedule.json");
        tokio::fs::write(path, b"{}").await.unwrap();
        assert!(load(&c).await.is_err());
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
