use super::*;

/// Returns the authenticated Seerr account identity for request attribution.
pub(crate) async fn account(State(config): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = config
        .seerr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Seerr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    Ok(Json(read_account(&client).await?))
}

/// Reads the authenticated account through the shared sanitized projection.
pub(crate) async fn read_account(client: &ArrClient<'_>) -> Result<Value, ApiError> {
    let account: Value = client
        .get_json(&Service::Seerr.status_path(), ERRORS)
        .await?;
    project_account(&account)
}

fn project_account(account: &Value) -> Result<Value, ApiError> {
    let id = account
        .get("id")
        .and_then(Value::as_u64)
        .filter(|id| *id > 0)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Compte Seerr non identifié"))?;
    Ok(json!({
        "id": id,
        "displayName": account.get("displayName").and_then(Value::as_str),
        "permissions": account.get("permissions").and_then(Value::as_u64)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_projection_excludes_credentials_and_email() {
        let account = project_account(&json!({
            "id": 42, "displayName": "Example", "permissions": 2,
            "email": "private", "apiKey": "secret"
        }))
        .unwrap();
        assert_eq!(account["id"], 42);
        assert!(account.get("email").is_none());
        assert!(account.get("apiKey").is_none());
        assert!(project_account(&json!({"id": 0})).is_err());
    }
}
