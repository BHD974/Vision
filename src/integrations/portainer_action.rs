//! Exact administrator actions with fresh state verification and one POST.
use super::*;

/// Only owner-approved container controls.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Action {
    Start,
    Restart,
}

impl Action {
    pub(super) fn verb(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Restart => "restart",
        }
    }

    pub(super) fn accepts(self, state: &str) -> bool {
        match self {
            Self::Start => matches!(state, "created" | "exited"),
            Self::Restart => state == "running",
        }
    }
}

fn exact(items: Vec<Container>, id: &str) -> Option<Container> {
    let mut matches = items.into_iter().filter(|item| item.id == id);
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

/// Starts a stopped container only after explicit administrator confirmation.
pub(super) async fn start(
    State(config): State<Shared>,
    Path((environment, id)): Path<(u64, String)>,
    Json(input): Json<Restart>,
) -> Result<Json<Value>, ApiError> {
    execute(&config, environment, &id, input, Action::Start).await
}

/// Loads the exact installation used for inventory and dispatch.
pub(super) async fn settings(config: &Shared) -> Result<Settings, ApiError> {
    SETTINGS
        .load(config)
        .await?
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Portainer non configuré"))
}

/// Shares the operation permit with configuration changes and approved restarts.
pub(super) async fn execute(
    config: &Shared,
    environment: u64,
    id: &str,
    input: Restart,
    action: Action,
) -> Result<Json<Value>, ApiError> {
    if !input.confirm || environment == 0 || !valid_container_id(id) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Confirme le conteneur et l’action",
        ));
    }
    let _operation = config.gateway.portainer_permit()?;
    let active = settings(config).await?;
    if matches!(action, Action::Start) || input.installation.is_some() {
        let expected = restart_policy::revision(config, &active, None).ok_or_else(unavailable)?;
        if input.installation.as_ref() != Some(&expected) {
            return Err(error(
                StatusCode::CONFLICT,
                "Installation Portainer modifiée",
            ));
        }
    }
    let client = Client::connect(config, &active).await?;
    let item = exact(client.containers(environment).await?, id)
        .ok_or_else(|| error(StatusCode::CONFLICT, "Conteneur absent ou ambigu"))?;
    if !action.accepts(&item.state) {
        return Err(error(
            StatusCode::CONFLICT,
            "État incompatible avec cette action",
        ));
    }
    client.send_action(environment, id, action).await?;
    let state = client
        .containers(environment)
        .await
        .ok()
        .and_then(|items| exact(items, id));
    Ok(Json(json!({"accepted":true,"container":state})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[test]
    fn only_explicit_states_allow_the_corresponding_action() {
        for state in ["created", "exited"] {
            assert!(Action::Start.accepts(state));
            assert!(!Action::Restart.accepts(state));
        }
        assert!(Action::Restart.accepts("running"));
        assert!(!Action::Start.accepts("running"));
        for state in ["", "paused", "restarting", "dead", "removing", "stopped"] {
            assert!(!Action::Start.accepts(state));
            assert!(!Action::Restart.accepts(state));
        }
    }

    #[tokio::test]
    async fn start_rechecks_before_and_after_and_denies_another_start() {
        let count = Arc::new(AtomicUsize::new(0));
        let reads = count.clone();
        let writes = count.clone();
        let app = Router::new()
            .route(
                "/api/endpoints/3/docker/containers/json",
                get(move || {
                    let stopped = reads.load(Ordering::SeqCst) == 0;
                    let state = if stopped { "exited" } else { "running" };
                    async move {
                        Json(json!([{"Id":"a".repeat(64),"Names":["/demo"],
                            "Image":"demo","State":state,"Status":"Demo"}]))
                    }
                }),
            )
            .route(
                "/api/endpoints/3/docker/containers/:id/start",
                post(move |Path(id): Path<String>| async move {
                    assert_eq!(id, "a".repeat(64));
                    writes.fetch_add(1, Ordering::SeqCst);
                    StatusCode::NO_CONTENT
                }),
            );
        let (url, server) = crate::router_tests::test_server(app).await;
        let dir = std::env::temp_dir().join(format!("start-{}", std::process::id()));
        let config = crate::router_tests::test_state(&dir);
        let settings = Settings {
            url,
            api_key: "test".into(),
        };
        SETTINGS.save(&config, &settings).await.unwrap();
        let Json(view) = containers(State(config.clone()), Path(3)).await.unwrap();
        let installation = view["installation"].as_str().unwrap().to_owned();
        let send = |confirm, installation| {
            start(
                State(config.clone()),
                Path((3, "a".repeat(64))),
                Json(Restart {
                    confirm,
                    installation,
                }),
            )
        };
        assert!(send(false, Some(installation.clone())).await.is_err());
        assert!(send(true, None).await.is_err());
        assert!(send(true, Some("changed".into())).await.is_err());
        let Json(result) = send(true, Some(installation.clone())).await.unwrap();
        assert_eq!(result["container"]["state"], "running");
        assert!(send(true, Some(installation)).await.is_err());
        assert_eq!(count.load(Ordering::SeqCst), 1);
        server.abort();
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
