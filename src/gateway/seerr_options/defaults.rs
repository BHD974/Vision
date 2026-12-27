//! Administrator-selected hints. Neither discovery nor saving prepares a request.
use super::*;
use crate::storage::json_file::JsonFile;
use axum::{extract::State, Json};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Category {
    Regular,
    Anime,
    Ambiguous,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Action {
    Read,
    Save { token: String },
    Clear,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    options: Options,
    change: Action,
}

type Preferences = BTreeMap<String, String>;

fn file(c: &Shared) -> JsonFile<Preferences> {
    JsonFile::new(c.seerr_file.with_file_name("seerr-preferences.json"))
}

fn unavailable(_: std::io::Error) -> ApiError {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Préférences Seerr indisponibles",
    )
}

fn slot(options: &Options) -> Result<String, ApiError> {
    if !matches!(options.media_type.as_str(), "movie" | "tv")
        || matches!(options.category, None | Some(Category::Ambiguous))
    {
        return Err(invalid());
    }
    serde_json::to_string(&(&options.media_type, options.is4k, options.category))
        .map_err(|_| invalid())
}

fn choices(
    settings: &RadarrSettings,
    key: &str,
    account: u64,
    rows: &[Value],
) -> Result<Vec<Value>, ApiError> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for row in rows {
        let id = row["serverId"].as_u64().ok_or_else(invalid)?;
        let folder = row["rootFolder"].as_str().ok_or_else(invalid)?;
        let label = arr_destination::label(folder).ok_or_else(invalid)?;
        if !seen.insert((id, label)) {
            return Err(invalid());
        }
        let bytes = serde_json::to_vec(&(
            "vision-seerr-preference-v1",
            &settings.url,
            key,
            account,
            id,
            folder,
        ))
        .map_err(|_| invalid())?;
        let secret = settings.api_key.as_bytes();
        let mut mac =
            <Hmac<Sha256> as hmac::KeyInit>::new_from_slice(secret).map_err(|_| invalid())?;
        mac.update(&bytes);
        let token = crate::security::crypto::lower_hex(&mac.finalize().into_bytes());
        result.push(json!({"serverId":id,"label":label,"token":token}));
    }
    Ok(result)
}

/// Projects a matching preference using only the calling credential's reference.
pub(super) async fn suggest(
    c: &Shared,
    settings: &RadarrSettings,
    options: &Options,
    account: u64,
    rows: &[Value],
    result: &mut Value,
) -> Result<(), ApiError> {
    let Ok(key) = slot(options) else {
        return Ok(());
    };
    let prefs = file(c).load_or_default().await.map_err(unavailable)?;
    if let Some(saved) = prefs.get(&key) {
        let index = choices(settings, &key, account, rows)
            .ok()
            .and_then(|list| list.iter().position(|item| item["token"] == *saved));
        result["suggestedDestination"] = index
            .map(|i| result["destinations"][i].clone())
            .unwrap_or(Value::Null);
    }
    Ok(())
}

/// Reads or replaces one preference under the administrator session router.
pub(crate) async fn manage(
    State(c): State<Shared>,
    Json(Request { options, change }): Json<Request>,
) -> Result<Json<Value>, ApiError> {
    let key = slot(&options)?;
    if options.tmdb_id.is_some() {
        return Err(invalid());
    }
    let (settings, account, rows) = tokio::time::timeout(TIMEOUT, load(&c, &options))
        .await
        .map_err(|_| invalid())??;
    let account = account["id"].as_u64().ok_or_else(invalid)?;
    let list = choices(&settings, &key, account, &rows)?;
    let _guard = c.seerr_request_lock.lock().await;
    if c.seerr
        .read()
        .await
        .as_ref()
        .is_none_or(|current| current.url != settings.url || current.api_key != settings.api_key)
    {
        return Err(invalid());
    }
    let store = file(&c);
    let mut prefs = store.load_or_default().await.map_err(unavailable)?;
    let known = |token: &str| list.iter().any(|item| item["token"] == token);
    match change {
        Action::Read => {}
        Action::Save { token } => {
            if !known(&token) {
                return Err(invalid());
            }
            prefs.insert(key.clone(), token);
            store.save(&prefs).await.map_err(unavailable)?;
        }
        Action::Clear => {
            prefs.remove(&key);
            store.save(&prefs).await.map_err(unavailable)?;
        }
    }
    let saved = prefs.get(&key);
    let selected = saved.filter(|token| known(token));
    Ok(Json(
        json!({"accountId":account,"choices":list,"selected":selected,
        "stale":saved.is_some() && selected.is_none()}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_bind_category_account_configuration_and_exact_path() {
        let mut settings = RadarrSettings {
            url: "https://example.invalid".into(),
            api_key: "test-secret".into(),
        };
        let row = json!({"serverId":0,"rootFolder":"/private/series"});
        let other = json!({"serverId":0,"rootFolder":"/other/series"});
        let rows = vec![row.clone()];
        let list = choices(&settings, "regular", 7, &rows).unwrap();
        assert!(!list[0].to_string().contains("/private"));
        assert!(!list[0].to_string().contains("test-secret"));
        assert_ne!(list, choices(&settings, "anime", 7, &rows).unwrap());
        assert_ne!(list, choices(&settings, "regular", 8, &rows).unwrap());
        assert!(choices(&settings, "regular", 7, &[row, other]).is_err());
        settings.api_key = "new".into();
        assert_ne!(list, choices(&settings, "regular", 7, &rows).unwrap());
    }
}
