use super::*;
use aes_gcm::aead::{rand_core::RngCore, OsRng};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Toggle {
    enabled: bool,
    mcp_enabled: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateKey {
    label: String,
    scopes: Vec<String>,
}

fn public_settings(settings: &GatewaySettings) -> Value {
    json!({
        "enabled": settings.enabled,
        "mcpEnabled": settings.mcp_enabled,
        "scopes": SCOPES,
        "keys": settings.keys.iter().filter(|key| !key.revoked).map(|key| json!({
            "id": key.id, "label": key.label, "scopes": key.scopes,
            "createdAt": key.created_at
        })).collect::<Vec<_>>(),
        "maxKeys": 16,
    })
}

/// Lists revocable key metadata, never token material or token hashes.
pub(crate) async fn status(State(c): State<Shared>) -> Json<Value> {
    let settings = c.gateway.settings.read().await;
    Json(public_settings(&settings))
}

/// Enables or disables access after persisting the change.
pub(crate) async fn update(
    State(c): State<Shared>,
    Json(input): Json<Toggle>,
) -> Result<Json<Value>, ApiError> {
    let _guard = c.gateway.update_lock.lock().await;
    let mut settings = c.gateway.settings.read().await.clone();
    settings.enabled = input.enabled;
    if let Some(enabled) = input.mcp_enabled {
        settings.mcp_enabled = enabled;
    }
    c.gateway.persist(settings.clone()).await?;
    Ok(Json(public_settings(&settings)))
}

fn valid_key_label(label: &str) -> bool {
    !label.is_empty() && label.chars().count() <= 60 && !label.chars().any(char::is_control)
}

/// Creates a random scoped key. The plaintext is returned exactly once.
pub(crate) async fn create_key(
    State(c): State<Shared>,
    Json(input): Json<CreateKey>,
) -> Result<Json<Value>, ApiError> {
    let label = input.label.trim();
    if !valid_key_label(label) || input.scopes.is_empty() || input.scopes.len() > SCOPES.len() {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Nom ou permissions Gateway invalides",
        ));
    }
    let mut scopes = input.scopes;
    scopes.sort();
    scopes.dedup();
    if scopes.is_empty() || scopes.iter().any(|scope| !SCOPES.contains(&scope.as_str())) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Permission Gateway inconnue",
        ));
    }
    let _guard = c.gateway.update_lock.lock().await;
    let mut settings = c.gateway.settings.read().await.clone();
    if settings.keys.iter().filter(|key| !key.revoked).count() >= 16 {
        return Err(error(
            StatusCode::CONFLICT,
            "Nombre maximal de clés atteint",
        ));
    }
    let mut random = [0u8; 32];
    OsRng.fill_bytes(&mut random);
    let token = format!(
        "agw_{}",
        random
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    );
    let hash = digest_token(&token);
    let id = hash[..16].to_owned();
    settings.keys.retain(|key| !key.revoked);
    settings.keys.push(GatewayKey {
        id: id.clone(),
        label: label.to_owned(),
        token_sha256: hash,
        scopes,
        created_at: crate::security::session::now(),
        revoked: false,
    });
    c.gateway.persist(settings.clone()).await?;
    Ok(Json(
        json!({"key":token,"id":id,"settings":public_settings(&settings)}),
    ))
}

/// Revokes one key permanently; a revoked key cannot authenticate again.
pub(crate) async fn revoke_key(
    State(c): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let _guard = c.gateway.update_lock.lock().await;
    let mut settings = c.gateway.settings.read().await.clone();
    let key = settings
        .keys
        .iter_mut()
        .find(|key| key.id == id && !key.revoked)
        .ok_or_else(|| error(StatusCode::NOT_FOUND, "Clé Gateway introuvable"))?;
    key.revoked = true;
    c.gateway.persist(settings.clone()).await?;
    Ok(Json(public_settings(&settings)))
}

/// Returns at most fifty scoped request records, excluding IP addresses and tokens.
pub(crate) async fn activity(State(c): State<Shared>) -> Json<Value> {
    let events = c.gateway.activity.lock().await.clone();
    Json(json!({"events":events.into_iter().rev().collect::<Vec<_>>()}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gateway_labels_reject_control_characters_and_oversized_names() {
        for label in ["local\nadmin", "local\radmin", "local\tadmin", ""] {
            assert!(!valid_key_label(label));
        }
        assert!(!valid_key_label(&"x".repeat(61)));
        assert!(valid_key_label("Local Gateway"));
        assert!(valid_key_label(&"x".repeat(60)));
    }

    #[test]
    fn public_snapshot_never_contains_hashes_or_secrets() {
        let settings = GatewaySettings {
            enabled: true,
            mcp_enabled: false,
            keys: vec![GatewayKey {
                id: "key".into(),
                label: "Local".into(),
                token_sha256: "PRIVATE".into(),
                scopes: vec!["status".into()],
                created_at: 1,
                revoked: false,
            }],
        };
        let printed = public_settings(&settings).to_string();
        assert!(!printed.contains("PRIVATE"));
        assert!(printed.contains("Local"));
    }
}
