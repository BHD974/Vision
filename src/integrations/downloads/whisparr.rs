use super::*;
use crate::{encrypt, security::network::NetworkPolicy};
use serde_json::{json, Value};

async fn probe(s: &RadarrSettings, policy: NetworkPolicy) -> Result<Value, ApiError> {
    let client = ArrClient::new(s, policy).await?;
    let info: Value = client
        .get_json(
            "/api/v3/system/status",
            ReadErrors {
                transport: "Whisparr inaccessible",
                status: "Connexion Whisparr refusée",
                json: "Réponse Whisparr invalide",
            },
        )
        .await?;
    if !info["appName"]
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case("Whisparr"))
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Serveur Whisparr non identifié",
        ));
    }
    Ok(json!({"connected":true,"service":"whisparr","version":info["version"].as_str()}))
}

pub(crate) async fn status(State(c): State<Shared>) -> Json<Value> {
    let s = c.whisparr.read().await;
    Json(json!({"configured":s.is_some(),"url":s.as_ref().map(|settings|&settings.url)}))
}
pub(crate) async fn test(
    State(c): State<Shared>,
    Json(s): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(probe(&s, c.network_policy).await?))
}
pub(crate) async fn save(
    State(c): State<Shared>,
    Json(s): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    probe(&s, c.network_policy).await?;
    let token = c.access_token.as_deref().ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Code administrateur absent",
        )
    })?;
    let encrypted = encrypt(&s, token)
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Chiffrement impossible"))?;
    if let Some(parent) = c.whisparr_file.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Volume /config indisponible",
            )
        })?;
    }
    crate::storage::json_file::JsonFile::<()>::new(c.whisparr_file.clone())
        .save_bytes(&encrypted)
        .await
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Enregistrement Whisparr impossible",
            )
        })?;
    *c.whisparr.write().await = Some(s);
    Ok(Json(json!({"saved":true})))
}
