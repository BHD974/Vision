use super::Availability;
use crate::{
    arr_client::{ArrClient, ReadErrors},
    models::{RadarrSettings, Shared},
};
use serde::{Deserialize, Serialize};

const HISTORY_LIMIT: usize = 50;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Event {
    pub(super) id: u64,
    date: Option<String>,
    event_type: Option<String>,
    source_title: Option<String>,
    pub(super) movie_id: Option<u64>,
    pub(super) series_id: Option<u64>,
    episode_id: Option<u64>,
    #[serde(skip_serializing)]
    pub(super) download_id: Option<String>,
    #[serde(default)]
    import_confirmed: bool,
}

#[derive(Deserialize)]
struct Page {
    records: Vec<Event>,
}

#[derive(Serialize)]
pub(super) struct History {
    source: &'static str,
    availability: Availability,
    pub(super) items: Vec<Event>,
}

pub(super) async fn read(
    c: &Shared,
    settings: Option<RadarrSettings>,
    source: &'static str,
) -> History {
    let mut result = History {
        source,
        availability: Availability::Unconfigured,
        items: Vec::new(),
    };
    let Some(settings) = settings else {
        return result;
    };
    result.availability = Availability::Unavailable;
    let Ok(client) = ArrClient::new(&settings, c.network_policy).await else {
        return result;
    };
    let path = if source == "prowlarr" {
        "/api/v1/history"
    } else {
        "/api/v3/history"
    };
    let page: Result<Page, _> = client
        .get_json_with_text_query(
            path,
            &[
                ("page", "1"),
                ("pageSize", "50"),
                ("sortKey", "date"),
                ("sortDirection", "descending"),
            ],
            ReadErrors {
                transport: "Historique inaccessible",
                status: "Historique refusé",
                json: "Historique invalide",
            },
        )
        .await;
    if let Ok(page) = page {
        if page.records.len() > HISTORY_LIMIT {
            return result;
        }
        result.availability = Availability::Ok;
        result.items = page
            .records
            .into_iter()
            .filter(|event| event.id > 0)
            .map(|mut event| {
                event.import_confirmed = confirms_import(source, &event);
                event
            })
            .collect();
    }
    result
}

fn confirms_import(source: &str, event: &Event) -> bool {
    let media_identified = match source {
        "radarr" => event.movie_id.is_some_and(|id| id > 0),
        "sonarr" => {
            event.series_id.is_some_and(|id| id > 0) && event.episode_id.is_some_and(|id| id > 0)
        }
        _ => false,
    };
    media_identified
        && match event.event_type.as_deref() {
            Some("downloadFolderImported") => event
                .download_id
                .as_deref()
                .is_some_and(|id| !id.trim().is_empty()),
            Some("movieFolderImported") => source == "radarr",
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_explicit_arr_import_event_confirms_import() {
        let mut event: Event = serde_json::from_value(json!({
            "id": 1, "movieId": 2, "downloadId": "abc",
            "eventType": "downloadFolderImported",
            "data": {"private": "secret"}
        }))
        .unwrap();
        assert!(confirms_import("radarr", &event));
        assert!(!confirms_import("prowlarr", &event));
        event.event_type = Some("movieFolderImported".into());
        event.download_id = None;
        assert!(confirms_import("radarr", &event));
        assert!(!confirms_import("sonarr", &event));
        event.event_type = Some("downloadFolderImported".into());
        assert!(!confirms_import("radarr", &event));
        event.event_type = Some("grabbed".into());
        assert!(!confirms_import("radarr", &event));
        let value = serde_json::to_value(event).unwrap();
        assert!(value.get("data").is_none());
        assert!(value.get("downloadId").is_none());
    }
}
