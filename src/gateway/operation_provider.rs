//! Read-only provider validation for every delegated operation.
use super::*;
use crate::gateway::approvals::ArrEvidence;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "provider", content = "selection", rename_all = "snake_case")]
pub(super) enum Evidence {
    Arr(ArrEvidence),
    Release(Value),
    Consumed(grab::Phase),
    Container(Value),
    Lidarr {
        title: String,
        root_folder: String,
        quality_profile: String,
        metadata_profile: String,
    },
    Seerr {
        title: String,
        root_folder: String,
        account_id: u64,
        destination_id: u64,
    },
}

impl Evidence {
    // Preserve signed internal evidence, but do not disclose provider root paths.
    pub(super) fn public_view(&self) -> Value {
        let root = match self {
            Self::Release(_) | Self::Container(_) => return json!(self),
            Self::Consumed(_) => return Value::Null,
            Self::Arr(evidence) => &evidence.root_folder,
            Self::Lidarr { root_folder, .. } => root_folder,
            Self::Seerr { root_folder, .. } => root_folder,
        };
        let mut value = json!(self);
        if let Some(selection) = value["selection"].as_object_mut() {
            selection.remove("root_folder");
            selection.insert(
                "root_folder_label".into(),
                json!(crate::gateway::arr_destination::label(root)),
            );
        }
        value
    }
}

fn text_field(value: &Value, field: &str, max: usize) -> Result<String, ApiError> {
    value[field]
        .as_str()
        .filter(|text| {
            !text.trim().is_empty() && text.len() <= max && !text.chars().any(char::is_control)
        })
        .map(str::to_owned)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Sélection du service non vérifiée"))
}

/// Constructs the exact internal request selection from a typed delegated intent.
pub(in crate::gateway) fn seerr_input(intent: &Operation) -> Option<Value> {
    let (kind, tmdb_id, account_id, destination_id, root_folder, is_4k, seasons) = match intent {
        Operation::MovieRequest {
            tmdb_id,
            account_id,
            destination_id,
            root_folder,
            is_4k,
        } => (
            "movie",
            tmdb_id,
            account_id,
            destination_id,
            root_folder,
            is_4k,
            None,
        ),
        Operation::SeriesRequest {
            tmdb_id,
            account_id,
            destination_id,
            root_folder,
            is_4k,
            seasons,
        } => (
            "tv",
            tmdb_id,
            account_id,
            destination_id,
            root_folder,
            is_4k,
            Some(seasons),
        ),
        _ => return None,
    };
    let mut args = json!({"mediaType":kind,"mediaId":tmdb_id,"serverId":destination_id,
        "rootFolder":root_folder,"is4k":is_4k});
    if let Some(seasons) = seasons {
        args["seasons"] = json!(seasons);
    }
    // This is a read-only preview, never a manufactured human confirmation.
    Some(json!({"args":args,"account_id":account_id}))
}

async fn validate_inner(
    c: &Shared,
    credential: &GrantedCredential,
    intent: &Operation,
) -> Result<Evidence, ApiError> {
    if let Some(evidence) = approvals::validate_operation(c, intent).await? {
        return Ok(Evidence::Arr(evidence));
    }
    if let Operation::ArtistAdd {
        musicbrainz_id,
        root_folder_id,
        quality_profile_id,
        metadata_profile_id,
    } = intent
    {
        let value = crate::app::lidarr::add::gateway_preview(
            c,
            musicbrainz_id,
            *root_folder_id,
            *quality_profile_id,
            *metadata_profile_id,
        )
        .await?;
        return Ok(Evidence::Lidarr {
            title: text_field(&value, "title", 200)?,
            root_folder: text_field(&value, "root_folder", 2048)?,
            quality_profile: text_field(&value, "quality_profile", 512)?,
            metadata_profile: text_field(&value, "metadata_profile", 512)?,
        });
    }
    let mut input = seerr_input(intent).ok_or_else(denied)?;
    crate::gateway::seerr_options::resolve(c, credential, &mut input).await?;
    let args = serde_json::from_value(input["args"].clone())
        .map_err(|_| error(StatusCode::BAD_REQUEST, "Sélection Seerr invalide"))?;
    let Json(value) = crate::seerr::validate_intent(State(c.clone()), Json(args)).await?;
    let preview = &value["requestPreview"];
    if value["valid"] != true
        || value["availabilityVerified"] != true
        || value["accountId"] != input["account_id"]
        || preview["serverId"] != input["args"]["serverId"]
        || preview["rootFolder"] != input["args"]["rootFolder"]
    {
        return Err(error(
            StatusCode::CONFLICT,
            "Compte ou destination Seerr modifiés",
        ));
    }
    Ok(Evidence::Seerr {
        title: text_field(&value, "verifiedTitle", 512)?,
        root_folder: text_field(preview, "rootFolder", 2048)?,
        account_id: value["accountId"].as_u64().ok_or_else(denied)?,
        destination_id: preview["serverId"].as_u64().ok_or_else(denied)?,
    })
}

pub(super) fn warn(intent: &Operation, response: &mut Value) {
    let warning = match intent {
        Operation::MovieRequest { .. } | Operation::SeriesRequest { .. } => {
            "Seerr peut approuver la demande et lancer un téléchargement automatiquement."
        }
        Operation::ReleaseGrab {
            accept_profile_score: true,
            ..
        } => {
            "Confirmez cette release et ses motifs de rejet. La dérogation ponctuelle peut lancer un téléchargement et remplacer le fichier existant lors de l’import, sans modifier le profil ARR."
        }
        Operation::ReleaseGrab { .. } => {
            "Téléchargement ARR et import possibles. Confirmez la release exacte."
        }
        _ => return,
    };
    response["confirmationWarning"] = json!(warning);
}

pub(super) fn reject_retired(request: &Request) -> Result<(), ApiError> {
    let intent = match request {
        Request::Prepare { intent }
        | Request::Confirm { intent, .. }
        | Request::Discard { intent, .. } => intent,
        Request::Status { .. } => return Ok(()),
    };
    if matches!(
        intent,
        Operation::ContainerControl { .. } | Operation::ContainerRestart { .. }
    ) {
        return Err(approvals::portainer_review::retired());
    }
    Ok(())
}

// Check the complete release grant under the same settings guard as persistence.
pub(super) fn check_persist_scope(
    settings: &GatewaySettings,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    request: &Request,
    scope: &str,
) -> Result<(), ApiError> {
    if !settings.mcp_enabled
        || !credential.still_authorized(settings, origin, "mcp")
        || !credential.still_authorized(settings, origin, scope)
    {
        return Err(denied());
    }
    if let Request::Prepare {
        intent: Operation::ReleaseGrab {
            accept_profile_score,
            ..
        },
    } = request
    {
        if !approvals::release::delegated::allowed(
            settings,
            origin,
            credential,
            *accept_profile_score,
        ) {
            return Err(crate::gateway::arr_failure::ArrFailure::PermissionDenied.response());
        }
    }
    Ok(())
}

pub(super) fn grab_schema() -> Value {
    let id = json!({"type":"integer","minimum":1});
    let key = json!({"type":"string","pattern":"^[a-f0-9]{64}$"});
    json!({"oneOf":[
        {"type":"object","additionalProperties":false,"required":["source","movieId","selectionRef"],
         "properties":{"source":{"const":"radarr"},"movieId":id,"selectionRef":key}},
        {"type":"object","additionalProperties":false,"required":["source","seriesId","episodeId","selectionRef"],
         "properties":{"source":{"const":"sonarr"},"seriesId":id,"episodeId":id,"selectionRef":key}}
    ]})
}

pub(super) async fn validate(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    intent: &Operation,
) -> Result<Evidence, ApiError> {
    const VERIFY_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);
    if let Operation::ReleaseGrab {
        selection,
        accept_profile_score,
    } = intent
    {
        let grab = approvals::release::delegated::preview;
        use crate::gateway::arr_failure::ArrFailure;
        let preview = grab(c, origin, credential, selection, *accept_profile_score);
        return tokio::time::timeout(VERIFY_LIMIT, preview)
            .await
            .map_err(|_| ArrFailure::ReadTimeout.response())?
            .map(Evidence::Release);
    }
    tokio::time::timeout(VERIFY_LIMIT, validate_inner(c, credential, intent))
        .await
        .map_err(|_| {
            error(
                StatusCode::GATEWAY_TIMEOUT,
                "Vérification du service expirée",
            )
        })?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seerr_public_evidence_redacts_private_root_path() {
        let evidence = Evidence::Seerr {
            title: "Example".into(),
            root_folder: "/private/series".into(),
            account_id: 7,
            destination_id: 0,
        };
        let public = evidence.public_view();
        assert_eq!(public["selection"]["root_folder_label"], "series");
        assert_eq!(public["selection"]["account_id"], 7);
        assert_eq!(public["selection"]["destination_id"], 0);
        assert!(public["selection"].get("root_folder").is_none());
        assert!(!public.to_string().contains("/private/"));
        let internal = json!(evidence);
        assert_eq!(internal["selection"]["root_folder"], "/private/series");
    }

    #[test]
    fn seerr_preview_preserves_exact_destination_without_faking_confirmation() {
        let intent = Operation::SeriesRequest {
            tmdb_id: 42,
            account_id: 7,
            destination_id: 0,
            root_folder: "/series".into(),
            is_4k: false,
            seasons: vec![1, 3],
        };
        let input = seerr_input(&intent).unwrap();
        assert_eq!(input["args"]["serverId"], 0);
        assert_eq!(input["args"]["rootFolder"], "/series");
        assert_eq!(input["args"]["seasons"], json!([1, 3]));
        assert_eq!(input["account_id"], 7);
        assert!(input["args"].get("confirmation").is_none());
    }
}
