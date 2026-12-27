use super::{HistoryEvent, Source, ERRORS};
use crate::arr_client::ArrClient;
use serde_json::Value;

/// Classification based on entity-scoped import and deletion history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ImportKind {
    New,
    Upgrade,
}

impl ImportKind {
    pub(super) fn sonarr_kind(self, series_type: SeriesType) -> &'static str {
        match (series_type, self) {
            (SeriesType::Anime, Self::New) => "anime_episode",
            (SeriesType::Standard, Self::New) => "episode",
            (SeriesType::Anime, Self::Upgrade) => "anime_episode_upgrade",
            (SeriesType::Standard, Self::Upgrade) => "episode_upgrade",
        }
    }

    pub(super) fn kind(self, source: Source) -> &'static str {
        match (source, self) {
            (Source::Radarr, Self::New) => "movie",
            (Source::Sonarr, Self::New) => "episode",
            (Source::Lidarr, Self::New) => "music",
            (Source::Radarr, Self::Upgrade) => "movie_upgrade",
            (Source::Sonarr, Self::Upgrade) => "episode_upgrade",
            (Source::Lidarr, Self::Upgrade) => "music_upgrade",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SeriesType {
    Anime,
    Standard,
}

/// Classifies notification categories independently of Sonarr's search mode.
pub(super) fn notification_series_type(raw: &Value) -> Option<SeriesType> {
    let animated = raw["genres"].as_array().is_some_and(|genres| {
        genres.iter().filter_map(Value::as_str).any(|genre| {
            let genre = genre.trim();
            genre.eq_ignore_ascii_case("anime") || genre.eq_ignore_ascii_case("animation")
        })
    });
    if animated {
        return Some(SeriesType::Anime);
    }
    match raw["seriesType"].as_str() {
        Some("anime") => Some(SeriesType::Anime),
        Some("standard" | "daily") => Some(SeriesType::Standard),
        _ => None,
    }
}

pub(super) async fn series_type(
    client: &ArrClient<'_>,
    id: u64,
) -> Result<Option<SeriesType>, &'static str> {
    let series: Value = client
        .get_json(&format!("/api/v3/series/{id}"), ERRORS)
        .await
        .map_err(|_| "Sonarr series unavailable")?;
    if series["id"].as_u64() != Some(id) {
        return Ok(None);
    }
    Ok(notification_series_type(&series))
}

pub(super) fn classify(
    source: Source,
    event: &HistoryEvent,
    history: &[HistoryEvent],
    upgrades_enabled: bool,
) -> Option<ImportKind> {
    if matches!(source, Source::Lidarr) {
        return classify_music(event, history, upgrades_enabled);
    }
    if !file_id(event) {
        return None;
    }
    let same_entity = |previous: &HistoryEvent| match source {
        Source::Radarr => previous.movie_id == event.movie_id,
        Source::Sonarr => previous.episode_id == event.episode_id,
        Source::Lidarr => false,
    };
    let deletion = match source {
        Source::Radarr => "movieFileDeleted",
        Source::Sonarr => "episodeFileDeleted",
        Source::Lidarr => return None,
    };
    let latest = history
        .iter()
        .filter(|previous| previous.id < event.id && same_entity(previous))
        .filter(|previous| {
            matches!(
                previous.event_type.as_deref(),
                Some("downloadFolderImported" | "movieFolderImported")
            ) || previous.event_type.as_deref() == Some(deletion)
        })
        .max_by_key(|previous| previous.id);
    if let Some(previous) = latest {
        let upgraded = previous.event_type.as_deref() == Some(deletion)
            && previous
                .data
                .as_ref()
                .and_then(|d| d.get("reason").or_else(|| d.get("Reason")))
                .and_then(|value| value.as_str())
                == Some("Upgrade");
        return (upgraded && upgrades_enabled).then_some(ImportKind::Upgrade);
    }
    let current_present = history
        .iter()
        .any(|row| row.id == event.id && same_entity(row) && file_id(row));
    let ambiguous_earlier = history.iter().any(|row| {
        row.id < event.id
            && same_entity(row)
            && !matches!(
                row.event_type.as_deref(),
                Some("grabbed" | "downloadFailed" | "downloadIgnored")
            )
    });
    // First observed import is provisional when the provider has pruned history.
    (current_present && !ambiguous_earlier).then_some(ImportKind::New)
}

fn classify_music(
    event: &HistoryEvent,
    history: &[HistoryEvent],
    upgrades_enabled: bool,
) -> Option<ImportKind> {
    let download = event.download_id.as_deref()?;
    let same_album =
        |row: &HistoryEvent| row.album_id == event.album_id && row.artist_id == event.artist_id;
    let tracks: Vec<_> = history
        .iter()
        .filter(|row| {
            row.id < event.id
                && same_album(row)
                && row.download_id.as_deref() == Some(download)
                && row.event_type.as_deref() == Some("trackFileImported")
                && row.track_id.is_some_and(|id| id > 0)
                && file_id(row)
        })
        .collect();
    if tracks.is_empty() {
        return None;
    }
    let prior = history.iter().any(|row| {
        row.id < event.id
            && same_album(row)
            && row.download_id.as_deref() != Some(download)
            && matches!(
                row.event_type.as_deref(),
                Some("trackFileImported" | "downloadImported" | "trackFileDeleted")
            )
    });
    if !prior {
        return Some(ImportKind::New);
    }
    let upgraded = tracks.iter().any(|track| {
        history.iter().any(|row| {
            row.id < track.id
                && same_album(row)
                && row.track_id == track.track_id
                && row.event_type.as_deref() == Some("trackFileDeleted")
                && row
                    .data
                    .as_ref()
                    .and_then(|d| d.get("reason").or_else(|| d.get("Reason")))
                    .and_then(|v| v.as_str())
                    == Some("Upgrade")
        })
    });
    (upgraded && upgrades_enabled).then_some(ImportKind::Upgrade)
}

pub(super) fn file_id(event: &HistoryEvent) -> bool {
    event
        .data
        .as_ref()
        .and_then(|data| data.get("fileId").or_else(|| data.get("FileId")))
        .and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str()?.parse::<u64>().ok())
        })
        .is_some_and(|id| id > 0)
}

pub(super) fn message_title(kind: &str) -> &'static str {
    match kind {
        "movie_import" => "Vision · Film importé",
        "episode_import" => "Vision · Épisode importé",
        "anime_episode_import" => "Vision · Épisode anime importé",
        "music" => "Vision · Nouvel album",
        "music_upgrade" => "Vision · Album amélioré",
        "movie" => "Vision · Nouveau film",
        "movie_upgrade" => "Vision · Film amélioré",
        "episode" => "Vision · Nouvel épisode",
        "episode_upgrade" => "Vision · Épisode amélioré",
        "anime_episode" => "Vision · Nouvel épisode anime",
        "anime_episode_upgrade" => "Vision · Épisode anime amélioré",
        _ => "Vision · Média importé",
    }
}

#[test]
fn animation_genres_take_priority_over_search_mode() {
    use serde_json::json;

    for genre in ["Anime", "Animation", " ANIME ", "animation"] {
        let series = json!({"seriesType":"standard","genres":["Drama",genre]});
        assert_eq!(notification_series_type(&series), Some(SeriesType::Anime));
    }
    let series = json!({"seriesType":"standard","genres":["Drama","Animated discussion"]});
    assert_eq!(
        notification_series_type(&series),
        Some(SeriesType::Standard)
    );
    assert_eq!(
        notification_series_type(&json!({"seriesType":"anime"})),
        Some(SeriesType::Anime)
    );
    assert_eq!(
        notification_series_type(&json!({"seriesType":"unknown"})),
        None
    );
}
