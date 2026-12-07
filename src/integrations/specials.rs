use crate::arr_client::{ArrClient, ReadErrors};
use crate::storage::json_file::JsonFile;
use crate::{
    error,
    models::{
        Shared, SpecialHotfolderSettings, SpecialProwlarrClientSettings, VerifyProwlarrRelease,
    },
    prowlarr_protocol,
    prowlarr_verification::recheck_prowlarr_release,
    special_search_queries, ApiError,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde_json::{json, Value};

pub(super) async fn get_special_hotfolder_settings(
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    let settings = c.special_hotfolder.read().await;
    Ok(Json(
        json!({"enabled":settings.enabled,"downloadClientId":settings.download_client_id,"mode":"prowlarr_blackhole_manual_sonarr_import","downloadEnabled":false}),
    ))
}
async fn special_prowlarr_clients(c: &Shared) -> Result<Value, ApiError> {
    let prowlarr = c
        .prowlarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Prowlarr non configuré"))?;
    ArrClient::new(&prowlarr, c.network_policy)
        .await?
        .get_json(
            "/api/v1/downloadclient",
            ReadErrors {
                transport: "Clients Prowlarr inaccessibles",
                status: "Liste des clients Prowlarr refusée",
                json: "Clients Prowlarr invalides",
            },
        )
        .await
}

pub(super) async fn list_special_prowlarr_clients(
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    let entries = special_prowlarr_clients(&c).await?;
    let clients:Vec<Value>=entries.as_array().ok_or_else(||error(StatusCode::BAD_GATEWAY,"Format des clients Prowlarr invalide"))?
        .iter().filter(|item|item.get("id").and_then(Value::as_i64).is_some_and(|id|id>0))
        .map(|item|json!({"id":item.get("id"),"name":item.get("name"),"implementation":item.get("implementation"),"protocol":prowlarr_protocol(item.get("protocol")),"enabled":item.get("enable").and_then(Value::as_bool).unwrap_or(false)})).collect();
    Ok(Json(json!({"clients":clients})))
}
pub(super) async fn verify_special_prowlarr_client(c: &Shared, id: i64) -> Result<Value, ApiError> {
    if id <= 0 {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Identifiant du client Prowlarr invalide",
        ));
    }
    let entries = special_prowlarr_clients(c).await?;
    let clients = entries.as_array().ok_or_else(|| {
        error(
            StatusCode::BAD_GATEWAY,
            "Format des clients Prowlarr invalide",
        )
    })?;
    let mut matches = clients
        .iter()
        .filter(|item| item.get("id").and_then(Value::as_i64) == Some(id));
    let selected = matches.next().ok_or_else(|| {
        error(
            StatusCode::CONFLICT,
            "Client Prowlarr sélectionné introuvable",
        )
    })?;
    if matches.next().is_some() || selected.get("enable").and_then(Value::as_bool) != Some(true) {
        return Err(error(
            StatusCode::CONFLICT,
            "Client Prowlarr inactif ou ambigu",
        ));
    }
    if prowlarr_protocol(selected.get("protocol")) != Some("torrent") {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Sélectionne un client torrent actif",
        ));
    }
    Ok(
        json!({"id":id,"name":selected.get("name"),"implementation":selected.get("implementation"),"enabled":true}),
    )
}
pub(super) async fn test_special_hotfolder_settings(
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    let settings = c.special_hotfolder.read().await.clone();
    if !settings.enabled {
        return Ok(Json(
            json!({"ready":false,"reason":"Intégration special désactivée"}),
        ));
    }
    let client = verify_special_prowlarr_client(&c, settings.download_client_id).await?;
    Ok(Json(
        json!({"ready":true,"client":client,"downloadEnabled":false,"message":"Client Prowlarr special vérifié. Aucun téléchargement lancé."}),
    ))
}
pub(super) async fn save_special_hotfolder_settings(
    State(c): State<Shared>,
    Json(input): Json<SpecialProwlarrClientSettings>,
) -> Result<Json<Value>, ApiError> {
    if input.download_client_id < 0 {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Identifiant de client Prowlarr invalide",
        ));
    }
    if input.enabled {
        verify_special_prowlarr_client(&c, input.download_client_id).await?;
    }
    let settings = SpecialHotfolderSettings {
        enabled: input.enabled,
        download_client_id: input.download_client_id,
    };
    let mut guard = c.special_hotfolder.write().await;
    JsonFile::new(c.special_hotfolder_file.clone())
        .save(&settings)
        .await
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Enregistrement impossible",
            )
        })?;
    *guard = settings;
    Ok(Json(
        json!({"saved":true,"downloadEnabled":false,"message":"Client Prowlarr special enregistré. Import Sonarr exclusivement manuel."}),
    ))
}

// Read-only verification for a Prowlarr-only special: never submit its GUID to Sonarr.
pub(super) async fn verify_prowlarr_special(
    path: Path<(u64, u64)>,
    state: State<Shared>,
    input: Json<VerifyProwlarrRelease>,
) -> Result<Json<Value>, ApiError> {
    process_prowlarr_special(path, state, input, false).await
}
pub(super) async fn grab_prowlarr_special(
    path: Path<(u64, u64)>,
    state: State<Shared>,
    input: Json<VerifyProwlarrRelease>,
) -> Result<Json<Value>, ApiError> {
    process_prowlarr_special(path, state, input, true).await
}
pub(super) async fn process_prowlarr_special(
    Path((series_id, episode_id)): Path<(u64, u64)>,
    State(c): State<Shared>,
    Json(input): Json<VerifyProwlarrRelease>,
    grab: bool,
) -> Result<Json<Value>, ApiError> {
    if series_id == 0
        || episode_id == 0
        || input.guid.trim().is_empty()
        || input.guid.len() > 1024
        || input.indexer_id <= 0
        || input.title.trim().is_empty()
        || input.title.len() > 1024
        || input.size == 0
    {
        return Err(error(StatusCode::BAD_REQUEST, "Identité Prowlarr invalide"));
    }
    let sonarr = c
        .sonarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Sonarr non configuré"))?;
    let prowlarr = c
        .prowlarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Prowlarr non configuré"))?;
    let sonarr_client = ArrClient::new(&sonarr, c.network_policy).await?;
    let episode: Value = sonarr_client
        .get_json_with_status(
            &format!("/api/v3/episode/{episode_id}"),
            ReadErrors {
                transport: "Sonarr inaccessible",
                status: "Épisode introuvable",
                json: "Épisode Sonarr invalide",
            },
            StatusCode::NOT_FOUND,
        )
        .await?;
    if episode.get("id").and_then(Value::as_u64) != Some(episode_id)
        || episode.get("seriesId").and_then(Value::as_u64) != Some(series_id)
        || episode.get("seasonNumber").and_then(Value::as_u64) != Some(0)
    {
        return Err(error(StatusCode::BAD_REQUEST, "Épisode spécial invalide"));
    }
    // Replay a bounded set of server-derived discovery queries, rather than
    // relying on a full release filename that some indexers cannot search.
    let series: Value = sonarr_client
        .get_json_with_status(
            &format!("/api/v3/series/{series_id}"),
            ReadErrors {
                transport: "Série Sonarr inaccessible",
                status: "Série introuvable",
                json: "Série Sonarr invalide",
            },
            StatusCode::NOT_FOUND,
        )
        .await?;
    if series.get("id").and_then(Value::as_u64) != Some(series_id) {
        return Err(error(StatusCode::BAD_GATEWAY, "Série Sonarr incohérente"));
    }
    let episode_title = episode
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let series_title = series
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let alternate_titles: Vec<String> = series
        .get("alternateTitles")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("title").and_then(Value::as_str))
                .map(str::trim)
                .filter(|title| !title.is_empty() && title.len() <= 200)
                .take(30)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let queries = special_search_queries(episode_title, series_title, &alternate_titles);
    let client = ArrClient::new(&prowlarr, c.network_policy).await?;
    let verification =
        recheck_prowlarr_release(&client, queries.into_iter().take(8), None, &input).await?;
    let verified = matches!(verification, Some((_, false)));
    let ambiguous = matches!(verification, Some((_, true)));
    if grab {
        let settings = c.special_hotfolder.read().await.clone();
        if !settings.enabled {
            return Err(error(
                StatusCode::CONFLICT,
                "Le circuit Prowlarr special est désactivé",
            ));
        }
        verify_special_prowlarr_client(&c, settings.download_client_id).await?;
        let (mut release, false) = verification.ok_or_else(|| {
            error(
                StatusCode::CONFLICT,
                "Release introuvable ou ambiguë dans Prowlarr",
            )
        })?
        else {
            return Err(error(StatusCode::CONFLICT, "Release Prowlarr ambiguë"));
        };
        if prowlarr_protocol(release.get("protocol")) != Some("torrent") {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Seuls les torrents sont autorisés pour special",
            ));
        }
        let release_object = release
            .as_object_mut()
            .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Release Prowlarr invalide"))?;
        release_object.insert(
            "downloadClientId".to_string(),
            json!(settings.download_client_id),
        );
        let response = client
            .post("/api/v1/search")
            .json(&release)
            .send()
            .await
            .map_err(|_| {
                error(
                    StatusCode::BAD_GATEWAY,
                    "Envoi à Prowlarr impossible : vérifier son historique avant de réessayer",
                )
            })?;
        if !response.status().is_success() {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Prowlarr a refusé le grab : consulter son historique avant de réessayer",
            ));
        }
        // A successful HTTP response is not sufficient if the API returns a structured rejection.
        let body: Value = response.json().await.map_err(|_| {
            error(
                StatusCode::BAD_GATEWAY,
                "Réponse Prowlarr non vérifiable : consulter son historique avant de réessayer",
            )
        })?;
        if body.get("error").is_some()
            || body
                .get("errors")
                .and_then(Value::as_array)
                .is_some_and(|errors| !errors.is_empty())
        {
            return Err(error(
                StatusCode::BAD_GATEWAY,
                "Prowlarr a signalé une erreur : consulter son historique avant de réessayer",
            ));
        }
        return Ok(Json(
            json!({"seriesId":series_id,"episodeId":episode_id,"verifiedInProwlarr":true,
            "downloadStarted":true,"downloadClientId":settings.download_client_id,"manualSonarrImport":true}),
        ));
    }
    Ok(Json(
        json!({"seriesId":series_id,"episodeId":episode_id,"verifiedInProwlarr":verified,"prowlarrCounterpartAmbiguous":ambiguous,
        "episodeAssociationVerified":false,"grabAvailable":false,"downloadStarted":false}),
    ))
}
