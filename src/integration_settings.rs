use super::*;
use crate::arr_client::ArrClient;

pub(crate) async fn integration_settings_status(c: &Shared, service: Service) -> Json<Value> {
    let settings = match service {
        Service::Radarr => c.settings.read().await,
        Service::Sonarr => c.sonarr.read().await,
        Service::Prowlarr => c.prowlarr.read().await,
        Service::Plex => c.plex.read().await,
        Service::Quven => c.quven.read().await,
        Service::Tdarr => c.tdarr.read().await,
        Service::Gotify => c.gotify.read().await,
        Service::Seerr => c.seerr.read().await,
        Service::Lidarr => c.lidarr.read().await,
        Service::Rdt => return crate::rdt::status(axum::extract::State(c.clone())).await,
        Service::HomeAssistant => return Json(json!({"configured":false,"readOnly":true})),
    };
    Json(json!({"configured":settings.is_some(),"url":settings.as_ref().map(|s|&s.url)}))
}

pub(crate) async fn persist_integration_settings(
    c: &Shared,
    settings: &RadarrSettings,
    service: Service,
) -> Result<(), ApiError> {
    let token = c.access_token.as_ref().ok_or_else(|| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Code administrateur absent",
        )
    })?;
    let encrypted = encrypt(settings, token)
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "Chiffrement impossible"))?;
    let path = match service {
        Service::Radarr => &c.file,
        Service::Sonarr => &c.sonarr_file,
        Service::Prowlarr => &c.prowlarr_file,
        Service::Plex => &c.plex_file,
        Service::Quven => &c.quven_file,
        Service::Tdarr => &c.tdarr_file,
        Service::Gotify => &c.gotify_file,
        Service::Seerr => &c.seerr_file,
        Service::Lidarr => &c.lidarr_file,
        Service::Rdt => {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Utiliser la configuration RDT-Client",
            ))
        }
        Service::HomeAssistant => {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "Utiliser la configuration Home Assistant",
            ))
        }
    };
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Volume /config indisponible",
            )
        })?;
    }
    crate::storage::json_file::JsonFile::<()>::new(path.clone())
        .save_bytes(&encrypted)
        .await
        .map_err(|_| {
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Enregistrement impossible",
            )
        })?;
    Ok(())
}

pub(crate) async fn check_integration_connection(
    c: &Shared,
    settings: &RadarrSettings,
    service: Service,
) -> Result<(), ApiError> {
    integration_response(c, settings, service).await.map(drop)
}

/// Returns the successful response from the existing guarded ARR connection test.
pub(crate) async fn integration_response(
    c: &Shared,
    settings: &RadarrSettings,
    service: Service,
) -> Result<reqwest::Response, ApiError> {
    if matches!(
        service,
        Service::Plex
            | Service::Quven
            | Service::Tdarr
            | Service::Rdt
            | Service::Gotify
            | Service::Seerr
            | Service::HomeAssistant
    ) {
        return Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Utiliser la vérification dédiée au service",
        ));
    }
    let invalid_message = match service {
        Service::Radarr => "Adresse ou clé invalide",
        Service::Sonarr => "Adresse ou clé Sonarr invalide",
        Service::Prowlarr => "Adresse ou clé Prowlarr invalide",
        Service::Plex => "Adresse ou token Plex invalide",
        Service::Quven => "Adresse ou clé Quven invalide",
        Service::Tdarr => "Adresse ou clé Tdarr invalide",
        Service::Rdt => "Adresse ou identifiants RDT-Client invalides",
        Service::Gotify => "Adresse ou token Gotify invalide",
        Service::Seerr => "Adresse ou clé Seerr invalide",
        Service::Lidarr => "Adresse ou clé Lidarr invalide",
        Service::HomeAssistant => "Adresse ou jeton Home Assistant invalide",
    };
    if settings.url.len() > 2048
        || !c.network_policy.valid_url(&settings.url)
        || settings.api_key.trim().is_empty()
        || settings.api_key.len() > 512
    {
        return Err(error(StatusCode::BAD_REQUEST, invalid_message));
    }
    let (transport, rejected) = match service {
        Service::Radarr => ("Radarr inaccessible", "Radarr a refusé la connexion"),
        Service::Sonarr => ("Sonarr inaccessible", "Sonarr a refusé la connexion"),
        Service::Prowlarr => ("Prowlarr inaccessible", "Prowlarr a refusé la connexion"),
        Service::Plex => ("Plex inaccessible", "Plex a refusé la connexion"),
        Service::Quven => ("Quven inaccessible", "Quven a refusé la connexion"),
        Service::Tdarr => ("Tdarr inaccessible", "Tdarr a refusé la connexion"),
        Service::Rdt => (
            "RDT-Client inaccessible",
            "RDT-Client a refusé la connexion",
        ),
        Service::Gotify => ("Gotify inaccessible", "Gotify a refusé la connexion"),
        Service::Seerr => ("Seerr inaccessible", "Seerr a refusé la connexion"),
        Service::Lidarr => ("Lidarr inaccessible", "Lidarr a refusé la connexion"),
        Service::HomeAssistant => (
            "Home Assistant inaccessible",
            "Home Assistant a refusé la connexion",
        ),
    };
    ArrClient::new(settings, c.network_policy)
        .await?
        .check_status(&service.status_path(), transport, rejected)
        .await
}

pub(crate) async fn settings_status(State(c): State<Shared>) -> Result<Json<Value>, ApiError> {
    Ok(integration_settings_status(&c, Service::Radarr).await)
}
pub(crate) async fn test_settings(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    check_integration_connection(&c, &settings, Service::Radarr).await?;
    Ok(Json(json!({"connected":true})))
}
pub(crate) async fn save_settings(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    check_integration_connection(&c, &settings, Service::Radarr).await?;
    let mut stored = c.settings.write().await;
    persist_integration_settings(&c, &settings, Service::Radarr).await?;
    *stored = Some(settings);
    Ok(Json(json!({"saved":true})))
}
pub(crate) async fn test_sonarr_settings(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    check_integration_connection(&c, &settings, Service::Sonarr).await?;
    Ok(Json(json!({"connected":true,"service":"sonarr"})))
}
pub(crate) async fn sonarr_settings_status(
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    Ok(integration_settings_status(&c, Service::Sonarr).await)
}
pub(crate) async fn save_sonarr_settings(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    check_integration_connection(&c, &settings, Service::Sonarr).await?;
    let mut stored = c.sonarr.write().await;
    persist_integration_settings(&c, &settings, Service::Sonarr).await?;
    *stored = Some(settings);
    Ok(Json(json!({"saved":true})))
}
pub(crate) async fn test_prowlarr_settings(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    check_integration_connection(&c, &settings, Service::Prowlarr).await?;
    Ok(Json(json!({"connected":true,"service":"prowlarr"})))
}
pub(crate) async fn prowlarr_settings_status(
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    Ok(integration_settings_status(&c, Service::Prowlarr).await)
}
pub(crate) async fn save_prowlarr_settings(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    check_integration_connection(&c, &settings, Service::Prowlarr).await?;
    let mut stored = c.prowlarr.write().await;
    persist_integration_settings(&c, &settings, Service::Prowlarr).await?;
    *stored = Some(settings);
    Ok(Json(json!({"saved":true})))
}

/// Return the configured Lidarr URL without exposing credentials.
pub(crate) async fn lidarr_settings_status(
    State(c): State<Shared>,
) -> Result<Json<Value>, ApiError> {
    Ok(integration_settings_status(&c, Service::Lidarr).await)
}

/// Verify Lidarr connectivity with the supplied credentials.
pub(crate) async fn test_lidarr_settings(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    check_integration_connection(&c, &settings, Service::Lidarr).await?;
    Ok(Json(json!({"connected":true,"service":"lidarr"})))
}

/// Persist verified Lidarr credentials encrypted on the server.
pub(crate) async fn save_lidarr_settings(
    State(c): State<Shared>,
    Json(settings): Json<RadarrSettings>,
) -> Result<Json<Value>, ApiError> {
    check_integration_connection(&c, &settings, Service::Lidarr).await?;
    let mut stored = c.lidarr.write().await;
    persist_integration_settings(&c, &settings, Service::Lidarr).await?;
    *stored = Some(settings);
    Ok(Json(json!({"saved":true})))
}
