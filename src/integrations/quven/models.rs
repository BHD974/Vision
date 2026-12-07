use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ServerInfo {
    pub(crate) server_id: String,
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) api_version: u32,
    pub(crate) started_utc: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Library {
    id: String,
    name: String,
    kind: String,
    file_count: u64,
    last_scanned_utc: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct LibraryList {
    items: Vec<Library>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Statistics {
    movie_count: u64,
    show_count: u64,
    episode_count: u64,
    file_count: u64,
    total_storage_bytes: u64,
}

/// Privacy-gated viewer information exposed only when Quven authorizes it.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Viewer {
    id: String,
    name: Option<String>,
}

/// Privacy-gated playback device information, which may be absent.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Device {
    name: Option<String>,
    platform: Option<String>,
    client: Option<String>,
    is_local_network: Option<bool>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Session {
    media_id: String,
    title: String,
    kind: String,
    series_title: Option<String>,
    season_number: Option<u32>,
    episode_number: Option<u32>,
    position_seconds: u64,
    duration_seconds: Option<u64>,
    is_transcoding: bool,
    poster_url: Option<String>,
    playback_method: Option<String>,
    bitrate_kbps: Option<u64>,
    viewer: Option<Viewer>,
    device: Option<Device>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SessionList {
    items: Vec<Session>,
    observed_utc: String,
    refresh_after_seconds: u64,
    total_bitrate_kbps: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryEntry {
    media_id: String,
    title: String,
    kind: String,
    subtitle: Option<String>,
    started_utc: String,
    ended_utc: String,
    position_seconds: u64,
    watched_to_end: bool,
    poster_url: Option<String>,
    playback_method: Option<String>,
    bitrate_kbps: Option<u64>,
    viewer: Option<Viewer>,
    device: Option<Device>,
    tmdb_id: Option<u64>,
    imdb_id: Option<String>,
    tvdb_id: Option<u64>,
    series: Option<HistorySeries>,
    season_number: Option<u32>,
    episode_number: Option<u32>,
}

/// Catalogue identity of the parent series supplied by Quven.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct HistorySeries {
    series_id: String,
    title: String,
    tmdb_id: Option<u64>,
    imdb_id: Option<String>,
    tvdb_id: Option<u64>,
}

/// Reported history coverage, not a guarantee of complete viewing history.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryCoverage {
    oldest_started_utc: Option<String>,
    newest_started_utc: Option<String>,
    recorded_since_utc: Option<String>,
    imported_count: Option<u64>,
    recorded_count: Option<u64>,
    profile_count: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryPage {
    pub(crate) items: Vec<HistoryEntry>,
    pub(crate) total_count: u64,
    pub(crate) offset: u64,
    pub(crate) limit: u64,
    coverage: Option<HistoryCoverage>,
}

// Quven 1.5.19 adds optional playback and privacy-gated identity fields.
// Older v1 servers must remain readable without inventing method or viewer.
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, to_value};

    #[test]
    fn new_playback_fields_are_projected_only_when_quven_provides_them() {
        let session: SessionList = serde_json::from_value(json!({
            "items": [{
                "mediaId":"native-id", "title":"Film", "kind":"Movie",
                "seriesTitle":null, "seasonNumber":null, "episodeNumber":null,
                "positionSeconds":25, "durationSeconds":null,
                "isTranscoding":false, "posterUrl":null,
                "playbackMethod":"DirectStream", "bitrateKbps":12400,
                "viewer":{"id":"user-1","name":"Alex"},
                "device":{"name":"Salon","platform":"Linux","client":"web","isLocalNetwork":true}
            }],
            "observedUtc":"2026-11-30T00:00:00Z",
            "refreshAfterSeconds":10,
            "totalBitrateKbps":12400
        }))
        .unwrap();
        let data = to_value(session).unwrap();
        assert_eq!(data["items"][0]["playbackMethod"], "DirectStream");
        assert_eq!(data["items"][0]["viewer"]["name"], "Alex");
        assert_eq!(data["items"][0]["device"]["isLocalNetwork"], true);
        assert!(data["items"][0]["durationSeconds"].is_null());
        assert_eq!(data["totalBitrateKbps"], 12400);
        assert!(data["items"][0].get("apiKey").is_none());
    }

    #[test]
    fn legacy_sessions_and_history_keep_unknown_optional_values_null() {
        let session: SessionList = serde_json::from_value(json!({
            "items": [{
                "mediaId":"id","title":"Old","kind":"Movie",
                "seriesTitle":null,"seasonNumber":null,"episodeNumber":null,
                "positionSeconds":10,"durationSeconds":100,
                "isTranscoding":false,"posterUrl":null
            }],
            "observedUtc":"2026-11-30T00:00:00Z","refreshAfterSeconds":10
        }))
        .unwrap();
        let data = to_value(session).unwrap();
        assert!(data["items"][0]["playbackMethod"].is_null());
        assert!(data["items"][0]["viewer"].is_null());
        assert!(data["totalBitrateKbps"].is_null());
        let history: HistoryPage = serde_json::from_value(json!({
            "items": [{
                "mediaId":"id","title":"Old","kind":"Movie","subtitle":null,
                "startedUtc":"2026-11-29T00:00:00Z",
                "endedUtc":"2026-11-29T01:00:00Z",
                "positionSeconds":200,"watchedToEnd":true,"posterUrl":null
            }],
            "totalCount":1,"offset":0,"limit":50
        }))
        .unwrap();
        let data = to_value(history).unwrap();
        assert!(data["items"][0]["playbackMethod"].is_null());
        assert!(data["items"][0]["bitrateKbps"].is_null());
        assert!(data["items"][0]["viewer"].is_null());
    }

    #[test]
    fn history_preserves_catalogue_identity_and_coverage() {
        let history: HistoryPage = serde_json::from_value(json!({
            "items": [{
                "mediaId":"episode", "title":"Dark", "kind":"Episode",
                "startedUtc":"2026-11-29T00:00:00Z",
                "endedUtc":"2026-11-29T01:00:00Z",
                "positionSeconds":200, "watchedToEnd":true,
                "tvdbId":5947018, "seasonNumber":1, "episodeNumber":1,
                "series":{"seriesId":"show","title":"Dark","tmdbId":70523}
            }],
            "totalCount":1,"offset":0,"limit":50,
            "coverage":{"importedCount":0,"recordedCount":1,"profileCount":1}
        }))
        .unwrap();
        let data = to_value(history).unwrap();
        assert_eq!(data["items"][0]["series"]["tmdbId"], 70523);
        assert_eq!(data["items"][0]["tvdbId"], 5947018);
        assert_eq!(data["coverage"]["importedCount"], 0);
        assert!(data["coverage"]["recordedSinceUtc"].is_null());
    }

    #[test]
    fn privileged_history_fields_are_optional_but_preserved_when_present() {
        let history: HistoryPage = serde_json::from_value(json!({
            "items":[{
                "mediaId":"id","title":"Film","kind":"Movie","subtitle":null,
                "startedUtc":"2026-11-29T00:00:00Z",
                "endedUtc":"2026-11-29T01:00:00Z",
                "positionSeconds":60,"watchedToEnd":false,"posterUrl":null,
                "playbackMethod":"Transcode","bitrateKbps":8000,
                "viewer":null,"device":{"name":"TV","platform":null,"client":null,"isLocalNetwork":null}
            }],"totalCount":1,"offset":0,"limit":50
        }))
        .unwrap();
        let data = to_value(history).unwrap();
        assert_eq!(data["items"][0]["playbackMethod"], "Transcode");
        assert_eq!(data["items"][0]["device"]["name"], "TV");
        assert!(data["items"][0]["viewer"].is_null());
    }
}
