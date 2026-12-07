use crate::{error, storage::json_file::JsonFile, ApiError, Shared};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::Mutex;

static WRITE_LOCK: Mutex<()> = Mutex::const_new(());

pub(super) fn routes() -> Router<Shared> {
    Router::new().route("/api/settings/interface/:section", get(load).post(save))
}

#[derive(Deserialize)]
struct Update {
    value: Value,
    #[serde(default)]
    initialize: bool,
}

fn document(config: &Shared, section: &str) -> Result<JsonFile<Option<Value>>, ApiError> {
    let filename = match section {
        "sidebar" => "interface-sidebar.json",
        "modules" => "interface-modules.json",
        "languages" => "interface-languages.json",
        _ => return Err(error(StatusCode::NOT_FOUND, "Préférence inconnue")),
    };
    Ok(JsonFile::new(config.file.with_file_name(filename)))
}

fn validate(section: &str, value: &Value) -> bool {
    let Some(fields) = value.as_object() else {
        return false;
    };
    if section == "languages" {
        return fields.len() == 2
            && value["application"]
                .as_str()
                .is_some_and(crate::i18n::supported)
            && value["notifications"].as_str().is_some_and(|language| {
                language == "application" || crate::i18n::supported(language)
            });
    }
    let valid_brand = matches!(value["brand"].as_str(), Some("logo" | "name"));
    let ids = match section {
        "sidebar" if fields.len() == 2 && valid_brand => &value["order"],
        "modules" if fields.len() == 1 => &value["hidden"],
        _ => return false,
    };
    ids.as_array().is_some_and(|ids| {
        ids.len() <= 256
            && ids.iter().all(|id| {
                id.as_str().is_some_and(|id| {
                    !id.is_empty()
                        && id.len() <= 128
                        && id
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || b"#:_-".contains(&byte))
                })
            })
    })
}

fn storage_error(err: std::io::Error) -> ApiError {
    tracing::warn!(%err, "Interface preferences storage unavailable");
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Préférences d’interface indisponibles",
    )
}

async fn load(
    State(config): State<Shared>,
    Path(section): Path<String>,
) -> Result<Json<Option<Value>>, ApiError> {
    let value = document(&config, &section)?
        .load_or_default()
        .await
        .map_err(storage_error)?;
    Ok(Json(value))
}

async fn save(
    State(config): State<Shared>,
    Path(section): Path<String>,
    Json(update): Json<Update>,
) -> Result<Json<Option<Value>>, ApiError> {
    let file = document(&config, &section)?;
    if !validate(&section, &update.value) {
        return Err(error(StatusCode::BAD_REQUEST, "Préférences invalides"));
    }
    let _guard = WRITE_LOCK.lock().await;
    if update.initialize {
        let saved = file.load_or_default().await.map_err(storage_error)?;
        if saved.is_some() {
            return Ok(Json(saved));
        }
    }
    let saved = Some(update.value);
    file.save(&saved).await.map_err(storage_error)?;
    Ok(Json(saved))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn language_preferences_reject_invalid_values() {
        assert!(validate(
            "languages",
            &json!({"application":"it","notifications":"application"})
        ));
        assert!(validate(
            "languages",
            &json!({"application":"fr","notifications":"de"})
        ));
        assert!(!validate(
            "languages",
            &json!({"application":"xx","notifications":"fr"})
        ));
        assert!(!validate(
            "languages",
            &json!({"application":"fr","notifications":"xx"})
        ));
        assert!(!validate("languages", &json!({"application":"fr"})));
    }

    #[tokio::test]
    async fn migration_preserves_saved_preferences_and_sections_are_independent() {
        let dir = std::env::temp_dir().join(format!(
            "arrmanager-interface-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        tokio::fs::create_dir(&dir).await.unwrap();
        let config = crate::router_tests::test_state(&dir);
        let write = |section: &str, value, initialize| {
            save(
                State(config.clone()),
                Path(section.to_owned()),
                Json(Update { value, initialize }),
            )
        };

        let sidebar = json!({"brand":"logo","order":["#monitoring","#dashboard"]});
        let modules = json!({"hidden":["historique:historical-charts"]});
        assert!(write("sidebar", sidebar.clone(), true).await.is_ok());
        assert!(write("modules", modules.clone(), false).await.is_ok());
        assert!(write("sidebar", json!({"brand":"name","order":[]}), true)
            .await
            .is_ok());

        let languages = json!({"application":"it","notifications":"es"});
        assert!(write("languages", languages.clone(), false).await.is_ok());
        let initial = json!({"application":"fr","notifications":"application"});
        assert!(write("languages", initial, true).await.is_ok());

        let reopened = crate::router_tests::test_state(&dir);
        for (section, expected) in [
            ("sidebar", sidebar),
            ("modules", modules),
            ("languages", languages),
        ] {
            let actual = load(State(reopened.clone()), Path(section.to_owned()))
                .await
                .ok()
                .and_then(|response| response.0);
            assert_eq!(actual, Some(expected));
        }
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
