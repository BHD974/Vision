use serde::{Deserialize, Serialize};

/// Closed Recovery member identifiers, ordered by their serialized names.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Member {
    /// Independent DSM File Station account.
    Dsm,
    Jellyfin,
    Lidarr,
    PersonalIdentity,
    PersonalJellyfinIndex,
    PersonalMemory,
    PersonalPlexIndex,
    PersonalPlexMetadata,
    PersonalQuvenIndex,
    Plex,
    Prowlarr,
    Quven,
    QuvenMcp,
    Radarr,
    Sonarr,
    Tdarr,
    /// Independent TrueNAS API connection.
    Truenas,
    /// Independent Unraid API connection.
    Unraid,
    VerifiedPlaybackDatabase,
}
