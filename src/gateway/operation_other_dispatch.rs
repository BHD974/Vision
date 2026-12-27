//! Delegated Lidarr and Seerr dispatch using their existing checked write paths.
use super::*;

use crate::gateway::proposal::{
    Proposal, ProposalInput, ProposalKind, ProposalStatus, ProposalTarget,
};
use crate::gateway::seerr_readback;

fn proposal(
    record: &Record,
    title: &str,
    kind: ProposalKind,
    target: ProposalTarget,
    seasons: Option<Vec<u64>>,
) -> Proposal {
    Proposal {
        id: record.id.clone(),
        origin: record.origin.clone(),
        input: ProposalInput {
            kind,
            title: title.into(),
            justification: "Confirmation conversationnelle attestée par l’assistant".into(),
            consequences: {
                let mut value =
                    json!({"intent":record.intent,"selection":record.provider_evidence});
                if kind == ProposalKind::SeerrRequest {
                    value["installation_binding"] = json!(record.installation_binding);
                }
                value.to_string()
            },
            target: Some(target),
            seasons,
            constraints: None,
            release: None,
        },
        created_at: record.created_at,
        expires_at: record.expires_at,
        status: ProposalStatus::Attested,
        decided_at: None,
        execution_attempted_at: None,
        execution_request_id: None,
        release_attempt: None,
        portainer_record: None,
    }
}

fn artist_target(id: &str) -> ProposalTarget {
    // A UUID cannot be represented losslessly by the legacy numeric target field.
    // The full canonical identity remains in the source; zero is internal only.
    ProposalTarget {
        media_type: "artist".into(),
        external_id: 0,
        source: format!("musicbrainz:{}", id.to_ascii_lowercase()),
    }
}

async fn checked_settings(
    c: &Shared,
    credential: &GrantedCredential,
    record: &Record,
) -> Result<crate::models::RadarrSettings, ApiError> {
    let (store, service) = match &record.intent {
        Operation::ArtistAdd { .. } => (&c.lidarr, "lidarr-installation-v1"),
        Operation::MovieRequest { .. } | Operation::SeriesRequest { .. } => {
            (&c.seerr, "seerr-installation-v1")
        }
        _ => return Err(denied()),
    };
    let settings = store
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Service non configuré"))?;
    let expected = record
        .installation_binding
        .as_ref()
        .ok_or_else(invalid_confirmation)?;
    let actual = binding_for(credential, service, &settings)?;
    if !crate::security::session::constant_time_eq(expected, &actual) {
        return Err(invalid_confirmation());
    }
    Ok(settings)
}

pub(super) async fn dispatch(
    c: &Shared,
    origin: &GrantedOrigin,
    credential: &GrantedCredential,
    record: Record,
    evidence: Evidence,
) -> Result<Value, ApiError> {
    let settings = checked_settings(c, credential, &record).await?;
    let (attempted_at, request_id) = match (&record.intent, evidence) {
        (
            Operation::ArtistAdd {
                musicbrainz_id,
                root_folder_id,
                quality_profile_id,
                metadata_profile_id,
            },
            Evidence::Lidarr {
                title,
                root_folder,
                quality_profile,
                metadata_profile,
            },
        ) => {
            let item = proposal(
                &record,
                &title,
                ProposalKind::LidarrArtist,
                artist_target(musicbrainz_id),
                None,
            );
            let intent = serde_json::from_value(json!({
                "foreignArtistId":musicbrainz_id,"artistName":title,
                "rootFolderId":root_folder_id,"qualityProfileId":quality_profile_id,
                "metadataProfileId":metadata_profile_id
            }))
            .map_err(|_| invalid_confirmation())?;
            let selection = crate::app::lidarr::add::DelegatedSelection {
                settings: settings.clone(),
                evidence: json!({"title":title,"root_folder":root_folder,
                    "quality_profile":quality_profile,"metadata_profile":metadata_profile}),
            };
            let (_, Json(result), at) = crate::app::lidarr::add::create_inner(
                c,
                intent,
                Some(selection),
                approvals::reserve_delegated(c, origin, credential, item, &settings),
            )
            .await?;
            (at, result["artistId"].as_u64())
        }
        (
            Operation::MovieRequest { .. } | Operation::SeriesRequest { .. },
            Evidence::Seerr {
                title,
                account_id,
                root_folder,
                destination_id,
            },
        ) => {
            let mut input = provider::seerr_input(&record.intent).ok_or_else(denied)?;
            crate::gateway::seerr_options::bind_evidence(
                credential,
                &settings,
                &mut input,
                &root_folder,
            )?;
            let args = &input["args"];
            if input["account_id"] != account_id
                || args["rootFolder"] != root_folder
                || args["serverId"] != destination_id
            {
                return Err(invalid_confirmation());
            }
            let target = ProposalTarget {
                media_type: if args["mediaType"] == "tv" {
                    "series".into()
                } else {
                    "movie".into()
                },
                external_id: args["mediaId"].as_u64().ok_or_else(denied)?,
                source: "tmdb".into(),
            };
            let seasons = match &record.intent {
                Operation::SeriesRequest { seasons, .. } => {
                    Some(seasons.iter().map(|number| u64::from(*number)).collect())
                }
                _ => None,
            };
            let item = proposal(&record, &title, ProposalKind::SeerrRequest, target, seasons);
            let intent =
                serde_json::from_value(args.clone()).map_err(|_| invalid_confirmation())?;
            let selection = crate::seerr::DelegatedSelection {
                settings: settings.clone(),
                title,
                account_id,
            };
            let (_, Json(result), at) = crate::seerr::create_inner(
                c,
                intent,
                Some(selection),
                approvals::reserve_delegated(c, origin, credential, item, &settings),
            )
            .await?;
            (at, result["requestId"].as_u64())
        }
        _ => return Err(invalid_confirmation()),
    };
    let request_id = request_id
        .filter(|id| *id > 0)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Résultat du service incertain"))?;
    let Json(receipt) = approvals::record_receipt(c, &record.id, attempted_at, request_id).await?;
    let mut result = json!({"status":"submitted","confirmation_id":record.id,
        "authorization_source":"assistant_attestation","human_approval_verified":false,
        "execution":receipt["execution"]});
    if let Some(input) = provider::seerr_input(&record.intent) {
        result["seerrReadback"] =
            seerr_readback::read(c, origin, credential, &settings, &input, request_id).await;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artist_identity_is_lossless_and_case_insensitive() {
        let id = "12345678-1234-1234-1234-123456789abc";
        assert_eq!(artist_target(id), artist_target(&id.to_ascii_uppercase()));
        assert_ne!(
            artist_target(id),
            artist_target("12345678-1234-1234-1234-123456789abd")
        );
        assert_eq!(artist_target(id).source, format!("musicbrainz:{id}"));
    }
}
