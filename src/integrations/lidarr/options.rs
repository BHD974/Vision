use super::ERRORS;
use crate::{arr_client::ArrClient, error, models::Shared, ApiError};
use axum::{extract::State, http::StatusCode, Json};
use serde_json::{json, Value};
use std::collections::HashSet;

fn choices(items: &[Value], root: bool) -> Result<Vec<Value>, ApiError> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for item in items {
        let id = item.get("id").and_then(Value::as_u64).filter(|id| *id > 0);
        let name = item.get("name").and_then(Value::as_str);
        let path = item.get("path").and_then(Value::as_str);
        let Some(id) = id else {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Identifiant Lidarr invalide",
            ));
        };
        let Some(label) = (if root { path } else { name }) else {
            return Err(error(StatusCode::BAD_GATEWAY, "Option Lidarr invalide"));
        };
        if label.trim().is_empty() || !seen.insert(id) {
            return Err(error(StatusCode::BAD_GATEWAY, "Option Lidarr ambiguë"));
        }
        let mut option = json!({"id": id, "name": label});
        if root {
            option["path"] = json!(label);
            if let Some(name) = name.filter(|name| !name.trim().is_empty()) {
                option["name"] = json!(name);
            }
        }
        result.push(option);
    }
    Ok(result)
}

/// Reads available Lidarr choices from the pinned upstream service.
pub(super) async fn fetch(client: &ArrClient<'_>) -> Result<Value, ApiError> {
    let (quality, metadata, roots): (Vec<Value>, Vec<Value>, Vec<Value>) = tokio::try_join!(
        client.get_json("/api/v1/qualityprofile", ERRORS),
        client.get_json("/api/v1/metadataprofile", ERRORS),
        client.get_json("/api/v1/rootfolder", ERRORS),
    )?;
    Ok(json!({
        "qualityProfiles": choices(&quality, false)?,
        "metadataProfiles": choices(&metadata, false)?,
        "rootFolders": choices(&roots, true)?
    }))
}

/// Returns the configured Lidarr root folders and profile choices.
pub(crate) async fn options(State(config): State<Shared>) -> Result<Json<Value>, ApiError> {
    let settings = config
        .lidarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Lidarr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    Ok(Json(fetch(&client).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_explicit_and_project_only_required_fields() {
        let profiles =
            choices(&[json!({"id": 2, "name": "Lossless", "items": []})], false).unwrap();
        assert_eq!(profiles, vec![json!({"id": 2, "name": "Lossless"})]);
        let roots = choices(
            &[json!({"id": 1, "name": "Music", "path": "/music", "freeSpace": 100})],
            true,
        )
        .unwrap();
        assert_eq!(
            roots,
            vec![json!({"id": 1, "name": "Music", "path": "/music"})]
        );
        assert!(choices(&[], false).unwrap().is_empty());
    }

    #[test]
    fn malformed_or_duplicate_options_fail_closed() {
        assert!(choices(&[json!({"id": 0, "name": "Invalid"})], false).is_err());
        assert!(choices(&[json!({"id": 1, "name": "Missing path"})], true).is_err());
        let item = json!({"id": 1, "name": "Profile"});
        assert!(choices(&[item.clone(), item], false).is_err());
    }
}
