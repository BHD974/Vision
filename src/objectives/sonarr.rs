use super::*;
use crate::arr_client::{ArrClient, ReadErrors};
use crate::storage::json_file::JsonFile;

#[derive(Clone, Serialize, Deserialize, Default)]
pub(crate) struct SonarrObjectives {
    #[serde(default)]
    pub(crate) groups: Vec<Vec<String>>,
    #[serde(default)]
    pub(crate) profiles: std::collections::BTreeMap<String, MovieObjective>,
}
#[derive(Deserialize)]
pub(crate) struct SonarrObjectiveInput {
    pub(crate) scope: String,
    #[serde(default)]
    pub(crate) root: Option<String>,
    #[serde(default)]
    pub(crate) series_id: Option<u64>,
    #[serde(default)]
    pub(crate) season_number: Option<u64>,
    #[serde(default)]
    pub(crate) episode_id: Option<u64>,
    #[serde(default)]
    pub(crate) inherit: bool,
    #[serde(default)]
    pub(crate) additive: bool,
    #[serde(default)]
    pub(crate) groups: Vec<Vec<String>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum SonarrScope {
    Global,
    Library,
    Series,
    Season,
    Episode,
}

fn parse_sonarr_scope(scope: &str) -> Option<SonarrScope> {
    serde_json::from_value(Value::String(scope.to_owned())).ok()
}

pub(crate) fn sonarr_objective_key(input: &SonarrObjectiveInput) -> Option<String> {
    let series = input.series_id.filter(|id| *id > 0);
    match parse_sonarr_scope(&input.scope)? {
        SonarrScope::Global => Some("global".into()),
        SonarrScope::Library => input
            .root
            .as_ref()
            .filter(|r| !r.trim().is_empty() && r.len() <= 4096)
            .map(|r| format!("library:{r}")),
        SonarrScope::Series => series.map(|id| format!("series:{id}")),
        SonarrScope::Season => Some(format!("season:{}:{}", series?, input.season_number?)),
        SonarrScope::Episode => Some(format!(
            "episode:{}:{}",
            series?,
            input.episode_id.filter(|id| *id > 0)?
        )),
    }
}
pub(crate) async fn read_sonarr_objectives(c: &Config) -> Result<SonarrObjectives, ApiError> {
    let path = c.file.with_file_name("sonarr-objectives.json");
    JsonFile::<SonarrObjectives>::new(path)
        .load_or_default()
        .await
        .map_err(|err| {
            let message = if err.kind() == std::io::ErrorKind::InvalidData {
                "Objectifs Sonarr invalides"
            } else {
                "Lecture impossible"
            };
            error(StatusCode::INTERNAL_SERVER_ERROR, message)
        })
}
pub(crate) async fn get_sonarr_objectives(
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(json!(read_sonarr_objectives(&c).await?)))
}
pub(crate) async fn save_sonarr_objectives(
    State(c): State<Shared>,
    Json(mut input): Json<SonarrObjectiveInput>,
) -> Result<Json<Value>, ApiError> {
    let key = sonarr_objective_key(&input)
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Périmètre Sonarr invalide"))?;
    validate_objective_groups(&mut input.groups)?;
    // Removing an obsolete override must remain possible even if Sonarr is offline.
    if key != "global" && !input.inherit {
        let sonarr = c
            .sonarr
            .read()
            .await
            .clone()
            .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Sonarr non configuré"))?;
        if parse_sonarr_scope(&input.scope) == Some(SonarrScope::Library) {
            let roots = sonarr_roots(&c, &sonarr).await.ok_or_else(|| {
                error(
                    StatusCode::BAD_GATEWAY,
                    "Bibliothèques Sonarr indisponibles",
                )
            })?;
            if !roots.iter().any(|root| Some(root) == input.root.as_ref()) {
                return Err(error(
                    StatusCode::BAD_REQUEST,
                    "Bibliothèque Sonarr inconnue",
                ));
            }
        } else {
            let id = input.series_id.unwrap_or_default();
            let client = ArrClient::new(&sonarr, c.network_policy).await?;
            let series: Value = client
                .get_json(
                    &format!("/api/v3/series/{id}"),
                    ReadErrors {
                        transport: "Sonarr inaccessible",
                        status: "Série Sonarr non vérifiable",
                        json: "Réponse Sonarr invalide",
                    },
                )
                .await?;
            if series.get("id").and_then(Value::as_u64) != Some(id) {
                return Err(error(StatusCode::BAD_REQUEST, "Série Sonarr inconnue"));
            }
            if parse_sonarr_scope(&input.scope) == Some(SonarrScope::Season)
                && !series
                    .get("seasons")
                    .and_then(Value::as_array)
                    .is_some_and(|items| {
                        items.iter().any(|s| {
                            s.get("seasonNumber").and_then(Value::as_u64) == input.season_number
                        })
                    })
            {
                return Err(error(StatusCode::BAD_REQUEST, "Saison Sonarr inconnue"));
            }
            if parse_sonarr_scope(&input.scope) == Some(SonarrScope::Episode) {
                let ep = input.episode_id.unwrap_or_default();
                let episode: Value = client
                    .get_json(
                        &format!("/api/v3/episode/{ep}"),
                        ReadErrors {
                            transport: "Sonarr inaccessible",
                            status: "Épisode Sonarr non vérifiable",
                            json: "Réponse Sonarr invalide",
                        },
                    )
                    .await?;
                if episode.get("id").and_then(Value::as_u64) != Some(ep)
                    || episode.get("seriesId").and_then(Value::as_u64) != Some(id)
                {
                    return Err(error(StatusCode::BAD_REQUEST, "Épisode hors série"));
                }
            }
        }
    }
    let _guard = c.quality_lock.lock().await;
    let mut settings = read_sonarr_objectives(&c).await?;
    if key == "global" {
        settings.groups = input.groups;
    } else if input.inherit {
        settings.profiles.remove(&key);
    } else {
        if settings.profiles.len() >= 20000 && !settings.profiles.contains_key(&key) {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Limite des profils Sonarr atteinte",
            ));
        }
        settings.profiles.insert(
            key,
            MovieObjective {
                additive: input.additive,
                groups: input.groups,
            },
        );
    }
    let path = c.file.with_file_name("sonarr-objectives.json");
    JsonFile::new(path).save(&settings).await.map_err(|_| {
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Enregistrement impossible",
        )
    })?;
    Ok(Json(json!(settings)))
}

#[cfg(test)]
mod scope_tests {
    use super::*;

    #[test]
    fn legacy_sonarr_scope_json_keeps_the_same_wire_format() {
        for (label, kind) in [
            ("global", SonarrScope::Global),
            ("library", SonarrScope::Library),
            ("series", SonarrScope::Series),
            ("season", SonarrScope::Season),
            ("episode", SonarrScope::Episode),
        ] {
            assert_eq!(parse_sonarr_scope(label), Some(kind));
            assert_eq!(serde_json::to_value(kind).unwrap(), json!(label));
        }
        assert_eq!(parse_sonarr_scope("unknown"), None);
        assert_eq!(parse_sonarr_scope("Global"), None);
    }

    #[test]
    fn persisted_sonarr_objectives_remain_backward_compatible() {
        let raw = json!({
            "groups": [["AV1"]],
            "profiles": {
                "library:/series": {"additive": false, "groups": [["HDR10+"]]},
                "season:42:0": {"additive": true, "groups": [["VFF"]]}
            }
        });
        let stored: SonarrObjectives = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(serde_json::to_value(stored).unwrap(), raw);
    }
}
