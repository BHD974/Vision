//! Administrator-selected watches. Never expose names or raw Docker errors to the Gateway.
use super::*;

pub(super) fn problem(container: Option<&Container>) -> Option<&'static str> {
    let Some(container) = container else {
        return Some("conteneur introuvable");
    };
    match container.state.as_str() {
        "restarting" => Some("redémarrage persistant"),
        "created" => Some("conteneur créé sans démarrage observé"),
        "dead" => Some("conteneur en erreur"),
        "exited" => Some("conteneur arrêté, intention inconnue"),
        "running" if container.status.ends_with("(unhealthy)") => {
            Some("contrôle de santé en échec")
        }
        "running" if container.status.ends_with("(health: starting)") => {
            Some("contrôle de santé toujours en démarrage")
        }
        "running" => None,
        _ => Some("état de fonctionnement non confirmé"),
    }
}

pub(super) async fn notify(config: &Shared, watch: &Watch, reason: Option<&str>) -> bool {
    let (title, detail, priority) = match reason {
        Some(problem) => ("Portainer · conteneur à vérifier", problem, 5),
        None => ("Portainer · reprise observée", "conteneur en marche", 3),
    };
    let message = format!(
        "{} · environnement {} · {}",
        watch.name, watch.environment, detail
    );
    crate::gotify::post_message(config, title, &message, priority)
        .await
        .is_ok()
}

/// Projects alert evidence for the exact currently inspected container only.
pub(in crate::app::diagnostics::portainer) async fn summary(
    config: &Shared,
    environment: u64,
    id: &str,
) -> Value {
    let Ok(settings) = preferences(config).load_or_default().await else {
        return Value::Null;
    };
    let saved = state(config).load_or_default().await.ok();
    project(&settings, saved.as_ref(), environment, id)
}

/// Attaches the last local scan to a single page without issuing provider requests.
pub(in crate::app::diagnostics::portainer) async fn attach(config: &Shared, report: &mut Value) {
    let Some(environment) = report["environment"].as_u64() else {
        return;
    };
    let Some(items) = report["items"].as_array_mut() else {
        return;
    };
    let Ok(settings) = preferences(config).load_or_default().await else {
        return;
    };
    let saved = state(config).load_or_default().await.ok();
    for item in items {
        if let Some(id) = item["id"].as_str() {
            let evidence = project(&settings, saved.as_ref(), environment, id);
            item["monitoring"] = evidence;
        }
    }
}

fn project(
    settings: &Preferences,
    saved: Option<&HashMap<String, Incident>>,
    environment: u64,
    id: &str,
) -> Value {
    let selected = settings
        .containers
        .iter()
        .find(|watch| watch.environment == environment && watch.id == id);
    let Some(watch) = selected else {
        return json!({"exactWatch":false});
    };
    let Some(saved) = saved else {
        return Value::Null;
    };
    let incident = saved.get(&key(watch));
    json!({"exactWatch":true,"graceSeconds":settings.grace_seconds.max(120),
        "lastScanIncidentSince":incident.map(|item| item.since),
        "alertDelivered":incident.is_some_and(|item| item.notified)})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn incident_summary_is_exact_and_redacted() {
        let dir = std::env::temp_dir().join(format!("vision-watch-{}", std::process::id()));
        tokio::fs::create_dir(&dir).await.unwrap();
        let config = crate::router_tests::test_state(&dir);
        let id = "a".repeat(64);
        let watch = Watch {
            name: "private-name".into(),
            environment: 3,
            id: id.clone(),
        };
        let alert = Incident {
            since: 10,
            notified: true,
        };
        let saved = HashMap::from([(key(&watch), alert)]);
        preferences(&config)
            .save(&Preferences {
                containers: vec![watch],
                grace_seconds: 30,
            })
            .await
            .unwrap();
        state(&config).save(&saved).await.unwrap();
        let data = summary(&config, 3, &id).await;
        assert_eq!(data["alertDelivered"], true);
        assert_eq!(data["graceSeconds"], 120);
        assert_eq!(data["lastScanIncidentSince"], 10);
        assert!(!data.to_string().contains("private-name"));
        assert_eq!(summary(&config, 4, &id).await, json!({"exactWatch":false}));
        assert_eq!(summary(&config, 3, "other").await["exactWatch"], false);
        let mut page = json!({"environment":3,"items":[{"id":id},{"id":"other"}]});
        attach(&config, &mut page).await;
        assert_eq!(page["items"][0]["monitoring"], data);
        assert_eq!(page["items"][1]["monitoring"]["exactWatch"], false);
        page["environment"] = json!(4);
        attach(&config, &mut page).await;
        assert_eq!(page["items"][0]["monitoring"]["exactWatch"], false);
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
