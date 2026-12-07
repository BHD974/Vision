use crate::{models::RadarrSettings, Shared};
use axum::{extract::State, Json};
use serde_json::{json, Value};
use std::{future::Future, time::Duration};

const CHECK_TIMEOUT: Duration = Duration::from_secs(10);

async fn probe<F: Future<Output = bool>>(name: &str, configured: bool, task: F) -> Value {
    let status = if !configured {
        "SKIP"
    } else if matches!(tokio::time::timeout(CHECK_TIMEOUT, task).await, Ok(true)) {
        "PASS"
    } else {
        "FAIL"
    };
    json!({"check":name,"status":status})
}

async fn service<T, F, Fut>(
    name: &str,
    c: &Shared,
    settings: Option<RadarrSettings>,
    verify: F,
) -> Value
where
    F: FnOnce(Shared, RadarrSettings) -> Fut,
    Fut: Future<Output = Result<T, crate::ApiError>>,
{
    probe(name, settings.is_some(), async {
        match settings {
            Some(saved) => verify(c.clone(), saved).await.is_ok(),
            None => false,
        }
    })
    .await
}

/// Probes saved integration credentials through their existing guarded test handlers.
pub(crate) async fn checks(c: &Shared) -> Vec<Value> {
    let mut checks = Vec::new();
    checks.push(
        service(
            "Plex",
            c,
            c.plex.read().await.clone(),
            |state, settings| async move { crate::plex::test(State(state), Json(settings)).await },
        )
        .await,
    );
    checks.push(
        service(
            "Whisparr",
            c,
            c.whisparr.read().await.clone(),
            |state, settings| async move {
                crate::downloads::whisparr::test(State(state), Json(settings)).await
            },
        )
        .await,
    );
    checks.push(
        service(
            "Jellyfin",
            c,
            c.jellyfin.read().await.clone(),
            |state, settings| async move { crate::jellyfin::test(State(state), Json(settings)).await },
        )
        .await,
    );
    checks.push(
        service(
            "Quven",
            c,
            c.quven.read().await.clone(),
            |state, settings| async move { crate::quven::test(State(state), Json(settings)).await },
        )
        .await,
    );
    checks.push(
        service(
            "Tdarr",
            c,
            c.tdarr.read().await.clone(),
            |state, settings| async move { crate::tdarr::test(State(state), Json(settings)).await },
        )
        .await,
    );
    checks.push(
        service(
            "Seerr",
            c,
            c.seerr.read().await.clone(),
            |state, settings| async move { crate::seerr::test(State(state), Json(settings)).await },
        )
        .await,
    );
    checks.push(service("Gotify (serveur uniquement)", c, c.gotify.read().await.clone(), |state, settings| async move {
        crate::gotify::test(State(state), Json(settings)).await
    }).await);
    let rdt = c.rdt.read().await.clone();
    checks.push(
        probe("RDT-Client", rdt.is_some(), async {
            match rdt {
                Some(saved) => crate::rdt::test(State(c.clone()), Json(saved))
                    .await
                    .is_ok(),
                None => false,
            }
        })
        .await,
    );
    if c.deezer.read().await.enabled {
        checks.push(
            match tokio::time::timeout(CHECK_TIMEOUT, crate::deezer::test(State(c.clone()))).await {
                Ok(Ok(_)) => json!({"check":"Deezer","status":"PASS"}),
                _ => json!({"check":"Deezer","status":"FAIL"}),
            },
        );
    } else {
        checks.push(json!({"check":"Deezer","status":"SKIP"}));
    }
    checks
}
