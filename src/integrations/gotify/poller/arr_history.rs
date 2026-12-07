use super::*;

const MAX_PAGES: usize = 20;
const MAX_ENTITY_HISTORY: usize = 2_000;

pub(super) async fn fetch_page(
    client: &ArrClient<'_>,
    source: Source,
    page: usize,
) -> Result<HistoryPage, &'static str> {
    let number = page.to_string();
    let page: HistoryPage = client
        .get_json_with_text_query(
            source.path(),
            &[
                ("page", number.as_str()),
                ("pageSize", "100"),
                ("sortKey", "id"),
                ("sortDirection", "descending"),
            ],
            ERRORS,
        )
        .await
        .map_err(|_| "ARR history unavailable")?;
    if page.records.len() > MAX_HISTORY_RECORDS {
        return Err("ARR history exceeded page limit");
    }
    Ok(page)
}

// Require a complete bounded window before advancing the persistent cursor.
pub(super) async fn history(
    client: &ArrClient<'_>,
    source: Source,
    previous: Option<u64>,
) -> Result<Vec<HistoryEvent>, &'static str> {
    let mut records = Vec::new();
    let mut last_id = None;
    for number in 1..=MAX_PAGES {
        let page = fetch_page(client, source, number).await?;
        let short = page.records.len() < MAX_HISTORY_RECORDS;
        let mut events = page.records;
        events.sort_by_key(|event| std::cmp::Reverse(event.id));
        for event in events {
            if last_id.is_some_and(|id| event.id >= id) {
                return Err("ARR history changed during pagination");
            }
            last_id = Some(event.id);
            if previous.is_some_and(|id| event.id <= id) {
                return Ok(records);
            }
            records.push(event);
        }
        if previous.is_none() || short {
            return Ok(records);
        }
    }
    Err("ARR history window exceeds safe pagination limit")
}

// Consult official per-entity history before deciding whether an import replaces a file.
pub(super) async fn entity_history(
    client: &ArrClient<'_>,
    source: Source,
    event: &HistoryEvent,
) -> Result<Option<Vec<HistoryEvent>>, &'static str> {
    let (path, key, id) = match source {
        Source::Radarr => ("/api/v3/history/movie", "movieId", event.movie_id),
        Source::Sonarr => return episode_history(client, event).await,
        Source::Lidarr => {
            let (Some(artist), Some(album)) = (event.artist_id, event.album_id) else {
                return Ok(None);
            };
            let artist = artist.to_string();
            let album = album.to_string();
            let records: Vec<HistoryEvent> = client
                .get_json_with_text_query(
                    "/api/v1/history/artist",
                    &[("artistId", artist.as_str()), ("albumId", album.as_str())],
                    ERRORS,
                )
                .await
                .map_err(|_| "Lidarr album history unavailable")?;
            if records.len() > MAX_ENTITY_HISTORY {
                return Err("Lidarr album history exceeds safe limit");
            }
            return Ok(Some(records));
        }
    };
    let Some(id) = id.filter(|id| *id > 0) else {
        return Ok(None);
    };
    let id = id.to_string();
    let records: Vec<HistoryEvent> = client
        .get_json_with_text_query(path, &[(key, id.as_str())], ERRORS)
        .await
        .map_err(|_| "ARR entity history unavailable")?;
    if records.len() > MAX_ENTITY_HISTORY {
        return Err("ARR entity history exceeds safe limit");
    }
    Ok(Some(records))
}

async fn episode_history(
    client: &ArrClient<'_>,
    event: &HistoryEvent,
) -> Result<Option<Vec<HistoryEvent>>, &'static str> {
    let Some(id) = event.episode_id.filter(|id| *id > 0) else {
        return Ok(None);
    };
    let episode = id.to_string();
    let mut records = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for number in 1..=MAX_PAGES {
        let number = number.to_string();
        let page: HistoryPage = client
            .get_json_with_text_query(
                "/api/v3/history",
                &[
                    ("episodeId", episode.as_str()),
                    ("page", number.as_str()),
                    ("pageSize", "100"),
                    ("sortKey", "date"),
                    ("sortDirection", "descending"),
                ],
                ERRORS,
            )
            .await
            .map_err(|_| "Sonarr episode history unavailable")?;
        let short = page.records.len() < MAX_HISTORY_RECORDS;
        if page.records.len() > MAX_HISTORY_RECORDS {
            return Err("Sonarr episode history exceeded page limit");
        }
        for row in page.records {
            if row.episode_id != Some(id)
                || row.series_id != event.series_id
                || !seen.insert(row.id)
            {
                return Err("Sonarr episode history inconsistent");
            }
            records.push(row);
        }
        if short {
            return Ok(Some(records));
        }
    }
    Err("Sonarr episode history exceeds safe limit")
}
