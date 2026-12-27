use super::{identity, normalized_id, options, ERRORS};
use crate::{arr_client::ArrClient, error, models::Shared, ApiError};
use axum::{extract::State, http::StatusCode, Json};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ArtistIntent {
    foreign_artist_id: String,
    artist_name: String,
    quality_profile_id: u64,
    metadata_profile_id: u64,
    root_folder_id: u64,
    #[serde(default)]
    confirmed: bool,
}

struct ArtistReservation<'a> {
    pending: &'a std::sync::Mutex<HashSet<String>>,
    id: String,
}

impl<'a> ArtistReservation<'a> {
    fn acquire(
        pending: &'a std::sync::Mutex<HashSet<String>>,
        id: String,
    ) -> Result<Self, ApiError> {
        let mut active = pending.lock().map_err(|_| {
            error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Réservation Lidarr indisponible",
            )
        })?;
        if !active.insert(id.clone()) {
            return Err(error(StatusCode::CONFLICT, "Ajout Lidarr déjà en cours"));
        }
        Ok(Self { pending, id })
    }
}

impl Drop for ArtistReservation<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.pending.lock() {
            active.remove(&self.id);
        }
    }
}

fn validate(intent: &ArtistIntent) -> Result<String, ApiError> {
    let id = normalized_id(&intent.foreign_artist_id)
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Identifiant MusicBrainz invalide"))?;
    let name = intent.artist_name.trim();
    if name.is_empty()
        || name.len() > 200
        || name.chars().any(char::is_control)
        || intent.quality_profile_id == 0
        || intent.metadata_profile_id == 0
        || intent.root_folder_id == 0
    {
        return Err(error(StatusCode::BAD_REQUEST, "Choix Lidarr invalides"));
    }
    Ok(id)
}

fn selected<'a>(choices: &'a Value, field: &str, id: u64) -> Result<&'a Value, ApiError> {
    choices
        .get(field)
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(Value::as_u64) == Some(id))
        })
        .ok_or_else(|| {
            error(
                StatusCode::CONFLICT,
                "Profil ou dossier Lidarr indisponible",
            )
        })
}

fn canonical_artist(lookup: &[Value], id: &str, expected: Option<&str>) -> Result<Value, ApiError> {
    let mut matching = lookup
        .iter()
        .filter(|artist| identity(artist).as_deref() == Some(id));
    let artist = matching
        .next()
        .ok_or_else(|| error(StatusCode::CONFLICT, "Artiste introuvable dans Lidarr"))?;
    if matching.next().is_some() {
        return Err(error(StatusCode::CONFLICT, "Identité Lidarr ambiguë"));
    }
    let name = artist.get("artistName").and_then(Value::as_str);
    if name.is_none_or(|name| {
        name.trim().is_empty()
            || name.len() > 200
            || name.chars().any(char::is_control)
            || expected.is_some_and(|expected| expected != name)
    }) {
        return Err(error(
            StatusCode::CONFLICT,
            "Le nom de l'artiste a changé dans Lidarr",
        ));
    }
    Ok(artist.clone())
}

fn payload(artist: &Value, id: &str, intent: &ArtistIntent, path: &str) -> Value {
    json!({
        "artistName": artist["artistName"],
        "foreignArtistId": id,
        "qualityProfileId": intent.quality_profile_id,
        "metadataProfileId": intent.metadata_profile_id,
        "rootFolderPath": path,
        "monitored": true,
        "monitorNewItems": "all",
        "addOptions": {
            "monitor": "all",
            "albumsToMonitor": [],
            "monitored": true,
            "searchForMissingAlbums": false
        }
    })
}

async fn prepare(
    client: &ArrClient<'_>,
    intent: &ArtistIntent,
    id: &str,
    expected: Option<&str>,
) -> Result<(Value, Value), ApiError> {
    let artists: Vec<Value> = client.get_json("/api/v1/artist", ERRORS).await?;
    if artists
        .iter()
        .any(|artist| identity(artist).as_deref() == Some(id))
    {
        return Err(error(
            StatusCode::CONFLICT,
            "Artiste déjà présent dans Lidarr",
        ));
    }
    let term = format!("lidarr:{id}");
    let lookup: Vec<Value> = client
        .get_json_with_text_query("/api/v1/artist/lookup", &[("term", &term)], ERRORS)
        .await?;
    let artist = canonical_artist(&lookup, id, expected)?;
    let choices = options::fetch(client).await?;
    let quality = selected(&choices, "qualityProfiles", intent.quality_profile_id)?;
    let metadata = selected(&choices, "metadataProfiles", intent.metadata_profile_id)?;
    let root = selected(&choices, "rootFolders", intent.root_folder_id)?;
    let path = root
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| error(StatusCode::BAD_GATEWAY, "Dossier Lidarr invalide"))?;
    let evidence = json!({"title":artist["artistName"],"root_folder":path,
        "quality_profile":quality["name"],"metadata_profile":metadata["name"]});
    Ok((payload(&artist, id, intent, path), evidence))
}

/// Resolves exact MusicBrainz identity and configured choices without a provider write.
pub(crate) async fn gateway_preview(
    config: &Shared,
    foreign_artist_id: &str,
    root_folder_id: u64,
    quality_profile_id: u64,
    metadata_profile_id: u64,
) -> Result<Value, ApiError> {
    let id = normalized_id(foreign_artist_id)
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "Identifiant MusicBrainz invalide"))?;
    let intent = ArtistIntent {
        foreign_artist_id: id.clone(),
        artist_name: String::new(),
        root_folder_id,
        quality_profile_id,
        metadata_profile_id,
        confirmed: false,
    };
    let settings = config
        .lidarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Lidarr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let (_, evidence) = prepare(&client, &intent, &id, None).await?;
    Ok(evidence)
}

/// Rechecks artist identity, duplicates and choices without creating anything.
pub(crate) async fn preview(
    State(config): State<Shared>,
    Json(intent): Json<ArtistIntent>,
) -> Result<Json<Value>, ApiError> {
    let id = validate(&intent)?;
    let settings = config
        .lidarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Lidarr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let (body, _) = prepare(&client, &intent, &id, Some(intent.artist_name.trim())).await?;
    Ok(Json(json!({
        "valid": true,
        "confirmationRequired": true,
        "artistName": body["artistName"],
        "foreignArtistId": id,
        "qualityProfileId": intent.quality_profile_id,
        "metadataProfileId": intent.metadata_profile_id,
        "rootFolderId": intent.root_folder_id,
        "rootFolderPath": body["rootFolderPath"],
        "monitorWholeArtist": true,
        "searchForMissingAlbums": false
    })))
}

/// Adds a fully confirmed artist, with fresh duplicate and option checks.
pub(crate) async fn create(
    State(config): State<Shared>,
    Json(intent): Json<ArtistIntent>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let (status, value, _) = create_inner(&config, intent, None, std::future::ready(Ok(0))).await?;
    Ok((status, value))
}

/// Expected selection obtained from the signed conversational challenge.
pub(crate) struct DelegatedSelection {
    pub(crate) settings: crate::models::RadarrSettings,
    pub(crate) evidence: Value,
}

/// Runs the existing checked write path, with a durable reservation immediately before POST.
pub(crate) async fn create_inner(
    config: &Shared,
    intent: ArtistIntent,
    delegated: Option<DelegatedSelection>,
    reserve: impl std::future::Future<Output = Result<u64, ApiError>>,
) -> Result<(StatusCode, Json<Value>, u64), ApiError> {
    let id = validate(&intent)?;
    if delegated.is_none() && !intent.confirmed {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Confirmation Lidarr requise",
        ));
    }
    let _reservation = ArtistReservation::acquire(&config.lidarr_pending, id.clone())?;
    let settings = config
        .lidarr
        .read()
        .await
        .clone()
        .ok_or_else(|| error(StatusCode::SERVICE_UNAVAILABLE, "Lidarr non configuré"))?;
    let client = ArrClient::new(&settings, config.network_policy).await?;
    let (body, evidence) = prepare(&client, &intent, &id, Some(intent.artist_name.trim())).await?;
    if delegated.as_ref().is_some_and(|expected| {
        expected.settings.url != settings.url
            || expected.settings.api_key != settings.api_key
            || expected.evidence != evidence
    }) {
        return Err(error(StatusCode::CONFLICT, "Sélection Lidarr modifiée"));
    }
    let attempted_at = reserve.await?;
    // Delegated reservations already pin the configuration at the journal boundary.
    let current = if delegated.is_none() {
        let current = config.lidarr.read().await;
        if current
            .as_ref()
            .is_none_or(|value| value.url != settings.url || value.api_key != settings.api_key)
        {
            return Err(error(StatusCode::CONFLICT, "Configuration Lidarr modifiée"));
        }
        Some(current)
    } else {
        None
    };
    let response = client
        .post("/api/v1/artist")
        .json(&body)
        .send()
        .await
        .map_err(|_| {
            error(
                StatusCode::BAD_GATEWAY,
                "Ajout Lidarr incertain : vérifiez Lidarr",
            )
        })?;
    drop(current);
    if !matches!(response.status().as_u16(), 200 | 201) {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Ajout refusé ou incertain : vérifiez Lidarr",
        ));
    }
    let created: Value = ArrClient::parse_json_response(response, ERRORS)
        .await
        .map_err(|_| {
            error(
                StatusCode::BAD_GATEWAY,
                "Ajout potentiellement réussi : vérifiez Lidarr",
            )
        })?;
    if identity(&created).as_deref() != Some(id.as_str())
        || created
            .get("id")
            .and_then(Value::as_u64)
            .is_none_or(|value| value == 0)
    {
        return Err(error(
            StatusCode::BAD_GATEWAY,
            "Réponse d'ajout Lidarr ambiguë : vérifiez Lidarr",
        ));
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "added": true,
            "foreignArtistId": id,
            "artistName": created["artistName"],
            "artistId": created["id"],
            "searchForMissingAlbums": false
        })),
        attempted_at,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intent() -> ArtistIntent {
        ArtistIntent {
            foreign_artist_id: "12345678-1234-1234-1234-123456789abc".into(),
            artist_name: "Example".into(),
            quality_profile_id: 1,
            metadata_profile_id: 2,
            root_folder_id: 3,
            confirmed: false,
        }
    }

    #[test]
    fn rejects_bad_identity_missing_choices_and_implicit_confirmation() {
        let mut input = intent();
        assert!(validate(&input).is_ok());
        assert!(!input.confirmed);
        input.quality_profile_id = 0;
        assert!(validate(&input).is_err());
        input.quality_profile_id = 1;
        input.artist_name = "Example\nAttack".into();
        assert!(validate(&input).is_err());
    }

    #[test]
    fn artist_identity_must_be_unique_and_canonical() {
        let input = intent();
        let artist = json!({"foreignArtistId": input.foreign_artist_id, "artistName": "Example"});
        assert!(canonical_artist(
            std::slice::from_ref(&artist),
            &input.foreign_artist_id,
            Some("Example")
        )
        .is_ok());
        assert!(canonical_artist(
            &[artist.clone(), artist],
            &input.foreign_artist_id,
            Some("Example")
        )
        .is_err());
        assert!(canonical_artist(&[], &input.foreign_artist_id, Some("Example")).is_err());
    }

    #[test]
    fn payload_disables_search_and_never_uses_client_supplied_path() {
        let input = intent();
        let artist = json!({"artistName": "Example", "apiKey": "secret", "path": "/hidden"});
        let body = payload(&artist, &input.foreign_artist_id, &input, "/music");
        assert_eq!(body["addOptions"]["searchForMissingAlbums"], false);
        assert_eq!(body["addOptions"]["monitor"], "all");
        assert_eq!(body["rootFolderPath"], "/music");
        assert!(body.get("apiKey").is_none());
        assert!(body.get("path").is_none());
    }

    #[test]
    fn prevents_simultaneous_submission_of_same_artist() {
        let pending = std::sync::Mutex::new(HashSet::new());
        let first = ArtistReservation::acquire(&pending, "artist".into()).unwrap();
        assert!(ArtistReservation::acquire(&pending, "artist".into()).is_err());
        drop(first);
        assert!(ArtistReservation::acquire(&pending, "artist".into()).is_ok());
    }
}
