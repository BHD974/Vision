use super::{valid_container_id, Client, Container};
use crate::{error, storage::json_file::JsonFile, ApiError, Shared};
use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Deserialize, Serialize)]
pub(super) struct Preferences {
    grace_seconds: u64,
    containers: Vec<Watch>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            grace_seconds: 120,
            containers: Vec::new(),
        }
    }
}

#[derive(Deserialize, Serialize, Eq, Hash, PartialEq)]
struct Watch {
    environment: u64,
    id: String,
    name: String,
}

#[derive(Deserialize, Serialize)]
struct Incident {
    since: u64,
    notified: bool,
}

fn preferences(config: &Shared) -> JsonFile<Preferences> {
    JsonFile::new(config.file.with_file_name("portainer-alerts.json"))
}

fn state(config: &Shared) -> JsonFile<HashMap<String, Incident>> {
    JsonFile::new(config.file.with_file_name("portainer-alert-incidents.json"))
}

fn unavailable() -> ApiError {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Préférences Portainer indisponibles",
    )
}

pub(super) async fn status(State(config): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = preferences(&config)
        .load_or_default()
        .await
        .map_err(|_| unavailable())?;
    Ok(Json(json!(Preferences {
        grace_seconds: settings.grace_seconds.max(120),
        ..settings
    })))
}

pub(super) async fn save(
    State(config): State<Shared>,
    Json(input): Json<Preferences>,
) -> Result<Json<Value>, ApiError> {
    let keys: HashSet<_> = input
        .containers
        .iter()
        .map(|watch| (watch.environment, &watch.id))
        .collect();
    if !(120..=3600).contains(&input.grace_seconds)
        || input.containers.len() > 100
        || keys.len() != input.containers.len()
        || input.containers.iter().any(|watch| {
            watch.environment == 0
                || !valid_container_id(&watch.id)
                || watch.name.trim().is_empty()
                || watch.name.len() > 128
                || watch.name.chars().any(char::is_control)
        })
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Surveillance Portainer invalide",
        ));
    }
    preferences(&config)
        .save(&input)
        .await
        .map_err(|_| unavailable())?;
    Ok(Json(json!({"saved":true})))
}

fn problem(container: Option<&Container>) -> Option<&'static str> {
    match container {
        None => Some("conteneur introuvable"),
        Some(container) if container.state != "running" => Some("conteneur à l’arrêt ou en erreur"),
        Some(container) if container.status.ends_with("(unhealthy)") => {
            Some("contrôle de santé en échec")
        }
        Some(container) if container.status.ends_with("(health: starting)") => {
            Some("contrôle de santé toujours en démarrage")
        }
        _ => None,
    }
}

async fn scan(config: &Shared, now: u64) -> Result<(), ApiError> {
    let settings = preferences(config)
        .load_or_default()
        .await
        .map_err(|_| unavailable())?;
    let file = state(config);
    let mut incidents = file.load_or_default().await.map_err(|_| unavailable())?;
    let watched_keys: HashSet<_> = settings.containers.iter().map(key).collect();
    let before = incidents.len();
    incidents.retain(|key, _| watched_keys.contains(key));
    let mut changed = incidents.len() != before;
    if settings.containers.is_empty() {
        if changed {
            file.save(&incidents).await.map_err(|_| unavailable())?;
        }
        return Ok(());
    }

    let Some(client) = Client::stored(config).await? else {
        return Ok(());
    };
    let environments: HashSet<_> = settings
        .containers
        .iter()
        .map(|watch| watch.environment)
        .collect();
    for environment in environments {
        let Ok(containers) = client.containers(environment).await else {
            // An unreachable environment cannot establish continuous downtime.
            // Keep delivered incidents to avoid duplicate alerts after recovery.
            for watch in settings
                .containers
                .iter()
                .filter(|watch| watch.environment == environment)
            {
                let key = key(watch);
                if incidents.get(&key).is_some_and(|item| !item.notified) {
                    incidents.remove(&key);
                    changed = true;
                }
            }
            continue;
        };
        for watch in settings
            .containers
            .iter()
            .filter(|watch| watch.environment == environment)
        {
            let key = key(watch);
            let Some(problem) = problem(resolve_container(watch, &containers)) else {
                changed |= incidents.remove(&key).is_some();
                continue;
            };
            let incident = incidents.entry(key).or_insert_with(|| {
                changed = true;
                Incident {
                    since: now,
                    notified: false,
                }
            });
            if incident.notified
                || now.saturating_sub(incident.since) < settings.grace_seconds.max(120)
            {
                continue;
            }
            let message = format!(
                "{} · environnement {} · {}",
                watch.name, watch.environment, problem
            );
            if crate::gotify::post_message(config, "Portainer · conteneur à vérifier", &message, 5)
                .await
                .is_ok()
            {
                incident.notified = true;
                changed = true;
            }
        }
    }
    if changed {
        file.save(&incidents).await.map_err(|_| unavailable())?;
    }
    Ok(())
}

fn resolve_container<'a>(watch: &Watch, containers: &'a [Container]) -> Option<&'a Container> {
    if let Some(item) = containers.iter().find(|item| item.id == watch.id) {
        return Some(item);
    }
    let name = watch.name.trim_start_matches('/');
    let mut matches = containers.iter().filter(|item| {
        item.names
            .iter()
            .any(|candidate| candidate.trim_start_matches('/') == name)
    });
    let item = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(item)
}

fn key(watch: &Watch) -> String {
    format!("{}:{}", watch.environment, watch.id)
}

pub(crate) async fn collect(config: Shared) {
    let mut interval = tokio::time::interval(Duration::from_secs(30));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if scan(&config, now).await.is_err() {
            tracing::debug!("Portainer alert scan unavailable");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn alert_obeys_grace_period_and_is_sent_once_per_incident() {
        use axum::{
            http::HeaderMap,
            routing::{get, post},
            Router,
        };
        use std::sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            Arc,
        };

        let running = Arc::new(AtomicBool::new(false));
        let deliveries = Arc::new(AtomicUsize::new(0));
        let reachable = Arc::new(AtomicBool::new(true));
        let app = Router::new()
            .route(
                "/api/endpoints/1/docker/containers/json",
                get({
                    let running = running.clone();
                    let reachable = reachable.clone();
                    move || {
                        let running = running.load(Ordering::SeqCst);
                        let reachable = reachable.load(Ordering::SeqCst);
                        async move {
                            if !reachable {
                                return (StatusCode::SERVICE_UNAVAILABLE, Json(json!([])));
                            }
                            (
                                StatusCode::OK,
                                Json(json!([{
                                    "Id":"a".repeat(64),"Names":["/plex"],"Image":"plex",
                                    "State":if running {"running"} else {"exited"},
                                    "Status":if running {"Up"} else {"Exited (1)"}
                                }])),
                            )
                        }
                    }
                }),
            )
            .route(
                "/message",
                post({
                    let deliveries = deliveries.clone();
                    move |headers: HeaderMap, Json(body): Json<Value>| {
                        let deliveries = deliveries.clone();
                        async move {
                            assert_eq!(headers["x-gotify-key"], "mock-token");
                            assert!(body["message"].as_str().unwrap().contains("plex"));
                            deliveries.fetch_add(1, Ordering::SeqCst);
                            Json(json!({"id":1}))
                        }
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let dir = std::env::temp_dir().join(format!(
            "arrmanager-portainer-gotify-{}-{}",
            std::process::id(),
            address.port()
        ));
        let config = crate::router_tests::test_state(&dir);
        let url = format!("http://{address}");
        super::super::SETTINGS
            .save(
                &config,
                &super::super::Settings {
                    url: url.clone(),
                    api_key: "mock-portainer".into(),
                },
            )
            .await
            .unwrap();
        *config.gotify.write().await = Some(crate::models::RadarrSettings {
            url,
            api_key: "mock-token".into(),
        });
        preferences(&config)
            .save(&Preferences {
                grace_seconds: 30,
                containers: vec![Watch {
                    environment: 1,
                    id: "a".repeat(64),
                    name: "plex".into(),
                }],
            })
            .await
            .unwrap();

        scan(&config, 10).await.unwrap();
        running.store(true, Ordering::SeqCst);
        scan(&config, 90).await.unwrap();
        assert_eq!(deliveries.load(Ordering::SeqCst), 0);
        running.store(false, Ordering::SeqCst);

        for (now, expected) in [(100, 0), (219, 0), (220, 1), (250, 1)] {
            scan(&config, now).await.unwrap();
            assert_eq!(deliveries.load(Ordering::SeqCst), expected);
        }
        running.store(true, Ordering::SeqCst);
        scan(&config, 270).await.unwrap();
        running.store(false, Ordering::SeqCst);
        for (now, expected) in [(300, 1), (419, 1), (420, 2)] {
            scan(&config, now).await.unwrap();
            assert_eq!(deliveries.load(Ordering::SeqCst), expected);
        }
        running.store(true, Ordering::SeqCst);
        scan(&config, 450).await.unwrap();
        running.store(false, Ordering::SeqCst);
        scan(&config, 480).await.unwrap();
        reachable.store(false, Ordering::SeqCst);
        scan(&config, 600).await.unwrap();
        reachable.store(true, Ordering::SeqCst);
        scan(&config, 630).await.unwrap();
        assert_eq!(deliveries.load(Ordering::SeqCst), 2);
        scan(&config, 750).await.unwrap();
        assert_eq!(deliveries.load(Ordering::SeqCst), 3);
        reachable.store(false, Ordering::SeqCst);
        scan(&config, 780).await.unwrap();
        reachable.store(true, Ordering::SeqCst);
        scan(&config, 810).await.unwrap();
        assert_eq!(deliveries.load(Ordering::SeqCst), 3);
        server.abort();
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[test]
    fn recreated_container_is_found_by_exact_name() {
        let watch = Watch {
            environment: 2,
            id: "a".repeat(64),
            name: "arrmanager".into(),
        };
        let items = vec![Container {
            id: "b".repeat(64),
            names: vec!["/arrmanager".into()],
            image: "arrmanager".into(),
            state: "running".into(),
            status: "Up".into(),
        }];
        assert!(problem(resolve_container(&watch, &items)).is_none());
        assert!(problem(resolve_container(&watch, &[])).is_some());
    }

    #[test]
    fn only_a_running_container_without_an_unhealthy_result_clears_an_incident() {
        let mut container = Container {
            id: "a".repeat(64),
            names: vec!["/plex".into()],
            image: "plex".into(),
            state: "running".into(),
            status: "Up 3 minutes (healthy)".into(),
        };
        assert_eq!(problem(Some(&container)), None);
        container.status = "Up 3 minutes (unhealthy)".into();
        assert!(problem(Some(&container)).is_some());
        container.state = "exited".into();
        container.status = "Exited (1) 3 minutes ago".into();
        assert!(problem(Some(&container)).is_some());
        assert!(problem(None).is_some());
    }
}
