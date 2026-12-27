//! Closed recovery selection. Preview only; no file or provider access.
use super::recovery_member::Member;
use crate::{error, ApiError};
use axum::{http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Closed source identifiers shared by preview and the internal capture pipeline.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// Encrypted ARR integration settings.
    ArrSettings,
    /// Encrypted media integration settings.
    MediaSettings,
    /// Independent, encrypted DSM and Unraid settings.
    NasSettings,
    /// Independent TrueNAS credentials, separate for old archive compatibility.
    TruenasSettings,
    /// Personal identity and explicit preferences.
    PersonalMemory,
    /// Personal identity, indexes and metadata.
    PersonalHistory,
    /// Verified current Global Playback SQLite database.
    GlobalPlayback,
}

const SOURCES: [Source; 7] = [
    Source::ArrSettings,
    Source::MediaSettings,
    Source::PersonalMemory,
    Source::PersonalHistory,
    Source::GlobalPlayback,
    Source::NasSettings,
    Source::TruenasSettings,
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum SnapshotMethod {
    EncryptedSettings,
    AtomicDocument,
    CoordinatedDocuments,
    SqliteSnapshot,
}

impl Source {
    fn method(self) -> SnapshotMethod {
        match self {
            Self::ArrSettings | Self::MediaSettings | Self::NasSettings | Self::TruenasSettings => {
                SnapshotMethod::EncryptedSettings
            }
            Self::PersonalMemory => SnapshotMethod::AtomicDocument,
            Self::PersonalHistory => SnapshotMethod::CoordinatedDocuments,
            Self::GlobalPlayback => SnapshotMethod::SqliteSnapshot,
        }
    }

    // Identifiers describe a closed manifest, never browser-supplied paths.
    pub(super) fn members(self) -> &'static [Member] {
        match self {
            Self::ArrSettings => &[
                Member::Radarr,
                Member::Sonarr,
                Member::Lidarr,
                Member::Prowlarr,
            ],
            Self::MediaSettings => &[
                Member::Plex,
                Member::Quven,
                Member::QuvenMcp,
                Member::Jellyfin,
                Member::Tdarr,
            ],
            Self::TruenasSettings => &[Member::Truenas],
            Self::NasSettings => &[Member::Dsm, Member::Unraid],
            Self::PersonalMemory => &[Member::PersonalIdentity, Member::PersonalMemory],
            Self::PersonalHistory => &[
                Member::PersonalIdentity,
                Member::PersonalPlexIndex,
                Member::PersonalQuvenIndex,
                Member::PersonalJellyfinIndex,
                Member::PersonalPlexMetadata,
            ],
            Self::GlobalPlayback => &[Member::VerifiedPlaybackDatabase],
        }
    }

    fn descriptor(self) -> Value {
        json!({"id":self,"snapshotMethod":self.method(),"availability":"unknown",
            "selectionSupported":true,"backupReady":false,"memberIds":self.members(),
            "requiresVerifiedBinding":self == Self::GlobalPlayback})
    }
}

pub(super) fn valid_selection(sources: &[Source]) -> bool {
    !sources.is_empty()
        && sources.len() <= SOURCES.len()
        && !sources
            .iter()
            .enumerate()
            .any(|(index, source)| sources[..index].contains(source))
}

/// A preview accepts only known source identifiers, not filesystem paths.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Selection {
    sources: Vec<Source>,
}

/// Lists the fixed candidate recovery sources without probing their contents.
pub(crate) async fn catalog() -> Json<Value> {
    let sources: Vec<_> = SOURCES.into_iter().map(Source::descriptor).collect();
    Json(
        json!({"sources":sources,"mode":"previewOnly","executionAllowed":false,
        "externalSourcesSupported":false,"liveRestoreAllowed":false}),
    )
}

/// Validates an explicit selection without reading or writing any data.
pub(crate) async fn plan(Json(input): Json<Selection>) -> Result<Json<Value>, ApiError> {
    let sources = input.sources;
    if !valid_selection(&sources) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "Sélection de sauvegarde invalide",
        ));
    }
    let members: BTreeSet<_> = sources.iter().flat_map(|source| source.members()).collect();
    let requires_original_key = sources
        .iter()
        .any(|source| matches!(source.method(), SnapshotMethod::EncryptedSettings));
    let selected: Vec<_> = sources.into_iter().map(Source::descriptor).collect();
    Ok(Json(
        json!({"mode":"previewOnly","sources":selected,"memberIds":members,
        "executionAllowed":false,"backupCreated":false,"consistentSnapshot":false,
        "requiresIndependentRepositoryKey":true,"requiresOriginalDeploymentKey":requires_original_key,
        "liveRestoreAllowed":false,"credentialsExported":false}),
    ))
}
