use crate::{
    arr_client::{ArrClient, ReadErrors},
    error,
    models::{RadarrSettings, Shared},
    ApiError,
};
use axum::{extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
#[path = "downloads/association.rs"]
mod association;
#[path = "downloads/correlation.rs"]
mod correlation;
pub(crate) use correlation::canonical_hash;
#[path = "downloads/download_station.rs"]
pub(crate) mod download_station;
#[path = "downloads/episode_identity.rs"]
mod episode_identity;
#[path = "downloads/history.rs"]
mod history;
#[path = "downloads/nas_monitor.rs"]
pub(crate) mod nas_monitor;
#[path = "downloads/observed.rs"]
pub(crate) mod observed;
#[path = "downloads/qbittorrent.rs"]
pub(crate) mod qbittorrent;
#[path = "downloads/remote.rs"]
pub(crate) mod remote;
#[path = "downloads/transmission.rs"]
pub(crate) mod transmission;
#[path = "downloads/truenas.rs"]
pub(crate) mod truenas;
#[path = "downloads/unraid.rs"]
pub(crate) mod unraid;
#[path = "downloads/whisparr.rs"]
pub(crate) mod whisparr;
use correlation::{correlate, correlate_sources, Correlation, QueueIdentity, RdtIdentity};

const PAGE_SIZE: u64 = 100;
const MAX_PAGES: u64 = 20;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Radarr,
    Sonarr,
    Whisparr,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Availability {
    Ok,
    Partial,
    Unconfigured,
    Unavailable,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct QueueItem {
    id: u64,
    title: Option<String>,
    download_id: Option<String>,
    movie_id: Option<u64>,
    series_id: Option<u64>,
    episode_id: Option<u64>,
    size: Option<f64>,
    sizeleft: Option<f64>,
    status: Option<String>,
    tracked_download_status: Option<String>,
    tracked_download_state: Option<String>,
    timeleft: Option<String>,
    download_client: Option<String>,
    #[serde(default)]
    download_client_id: Option<i64>,
}

impl QueueItem {
    fn normalize(&mut self) {
        self.size = self.size.filter(|v| v.is_finite() && *v >= 0.0);
        self.sizeleft = self
            .sizeleft
            .filter(|v| v.is_finite() && *v >= 0.0 && self.size.is_none_or(|size| *v <= size));
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueuePage {
    page: u64,
    total_records: u64,
    records: Vec<QueueItem>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct QueueSnapshot {
    source: Source,
    availability: Availability,
    total_records: Option<u64>,
    items: Vec<QueueItem>,
}

async fn read_queue(
    c: &Shared,
    settings: &RadarrSettings,
    source: Source,
) -> Result<QueueSnapshot, ApiError> {
    let client = ArrClient::new(settings, c.network_policy).await?;
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let mut duplicates = HashSet::new();
    let mut total = None;
    let mut consistent = true;
    for page in 1..=MAX_PAGES {
        let page_text = page.to_string();
        let size_text = PAGE_SIZE.to_string();
        let response: Result<QueuePage, ApiError> = client
            .get_json_with_text_query(
                "/api/v3/queue",
                &[
                    ("page", &page_text),
                    ("pageSize", &size_text),
                    ("sortKey", "id"),
                    ("sortDirection", "ascending"),
                ],
                ReadErrors {
                    transport: "File de téléchargement inaccessible",
                    status: "Lecture de la file refusée",
                    json: "File de téléchargement invalide",
                },
            )
            .await;
        let data = match response {
            Ok(data) => data,
            Err(err) if page == 1 => return Err(err),
            Err(_) => break,
        };
        if data.page != page || data.records.len() as u64 > PAGE_SIZE {
            return Err(error(StatusCode::BAD_GATEWAY, "Pagination invalide"));
        }
        if total.is_some_and(|previous| previous != data.total_records) {
            consistent = false;
        }
        total = Some(data.total_records);
        let count = data.records.len() as u64;
        for mut item in data.records {
            if item.id == 0 || !seen.insert(item.id) {
                duplicates.insert(item.id);
                consistent = false;
                continue;
            }
            item.normalize();
            items.push(item);
        }
        if page * PAGE_SIZE >= data.total_records || count < PAGE_SIZE {
            items.retain(|item| !duplicates.contains(&item.id));
            let complete = consistent && items.len() as u64 == data.total_records;
            return Ok(QueueSnapshot {
                source,
                availability: if complete {
                    Availability::Ok
                } else {
                    Availability::Partial
                },
                total_records: if complete { total } else { None },
                items,
            });
        }
    }
    items.retain(|item| !duplicates.contains(&item.id));
    Ok(QueueSnapshot {
        source,
        availability: Availability::Partial,
        total_records: None,
        items,
    })
}

async fn snapshot(c: &Shared, settings: Option<RadarrSettings>, source: Source) -> QueueSnapshot {
    let availability = match settings {
        Some(settings) => match read_queue(c, &settings, source).await {
            Ok(result) => return result,
            Err(_) => Availability::Unavailable,
        },
        None => Availability::Unconfigured,
    };
    QueueSnapshot {
        source,
        availability,
        total_records: None,
        items: Vec::new(),
    }
}

/// Returns independent read-only queue snapshots for configured ARR services.
pub(crate) async fn queues(State(c): State<Shared>) -> Json<impl Serialize> {
    let radarr = c.settings.read().await.clone();
    let sonarr = c.sonarr.read().await.clone();
    let whisparr = c.whisparr.read().await.clone();
    let (radarr, sonarr, whisparr) = tokio::join!(
        snapshot(&c, radarr, Source::Radarr),
        snapshot(&c, sonarr, Source::Sonarr),
        snapshot(&c, whisparr, Source::Whisparr)
    );
    Json([radarr, sonarr, whisparr])
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CenterSnapshot {
    radarr: QueueSnapshot,
    sonarr: QueueSnapshot,
    whisparr: QueueSnapshot,
    rdt: TransferSummary<crate::rdt::models::TorrentSummary>,
    qbittorrent: TransferSummary<qbittorrent::Torrent>,
    transmission: TransferSummary<transmission::Torrent>,
    download_station: download_station::Snapshot,
    correlations: Vec<Correlation>,
    history: [history::History; 3],
    history_correlations: Vec<Correlation>,
    poster_associations: Vec<association::Association>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum TransferAvailability {
    Ok,
    Unconfigured,
    Unavailable,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TransferSummary<T> {
    state: TransferAvailability,
    items: Vec<T>,
}

impl<T> TransferSummary<T> {
    fn from_result(result: Result<Option<Vec<T>>, ApiError>) -> Self {
        let (state, items) = match result {
            Ok(Some(items)) => (TransferAvailability::Ok, items),
            Ok(None) => (TransferAvailability::Unconfigured, Vec::new()),
            Err(_) => (TransferAvailability::Unavailable, Vec::new()),
        };
        Self { state, items }
    }
}

/// Returns independently available sources and verified queue-to-RDT correlations.
pub(crate) async fn center(State(c): State<Shared>) -> Json<impl Serialize> {
    let radarr_settings = c.settings.read().await.clone();
    let sonarr_settings = c.sonarr.read().await.clone();
    let whisparr_settings = c.whisparr.read().await.clone();
    let rdt_settings = c.rdt.read().await.clone();
    let prowlarr_settings = c.prowlarr.read().await.clone();
    let (
        radarr,
        mut sonarr,
        whisparr,
        rdt,
        other_transfers,
        radarr_history,
        mut sonarr_history,
        prowlarr_history,
    ) = tokio::join!(
        snapshot(&c, radarr_settings.clone(), Source::Radarr),
        snapshot(&c, sonarr_settings.clone(), Source::Sonarr),
        snapshot(&c, whisparr_settings, Source::Whisparr),
        crate::rdt::read_summaries(&c, rdt_settings),
        async {
            tokio::join!(
                qbittorrent::read_summaries(&c),
                transmission::read_summaries(&c),
                download_station::snapshot(&c)
            )
        },
        history::read(&c, radarr_settings, "radarr"),
        history::read(&c, sonarr_settings.clone(), "sonarr"),
        history::read(&c, prowlarr_settings, "prowlarr")
    );
    episode_identity::resolve(
        &c,
        sonarr_settings.as_ref(),
        &mut sonarr,
        &mut sonarr_history,
    )
    .await;
    let rdt = TransferSummary::from_result(rdt);
    let qbittorrent = TransferSummary::from_result(other_transfers.0);
    let transmission = TransferSummary::from_result(other_transfers.1);
    let rdt_identifiers: Vec<RdtIdentity> = rdt
        .items
        .iter()
        .map(|item| RdtIdentity {
            torrent_id: item.torrent_id.clone(),
            hash: item.hash.clone(),
        })
        .collect();
    let identity = |snapshot: &QueueSnapshot| {
        snapshot
            .items
            .iter()
            .map(|item| QueueIdentity {
                id: item.id,
                download_id: item.download_id.clone(),
            })
            .collect::<Vec<_>>()
    };
    let mut correlations = if matches!(rdt.state, TransferAvailability::Ok) {
        correlate_sources(
            &[
                ("radarr", &identity(&radarr)),
                ("sonarr", &identity(&sonarr)),
                ("whisparr", &identity(&whisparr)),
            ],
            &rdt_identifiers,
        )
    } else {
        Vec::new()
    };
    let history_identity = |history: &history::History| {
        history
            .items
            .iter()
            .map(|event| QueueIdentity {
                id: event.id,
                download_id: event.download_id.clone(),
            })
            .collect::<Vec<_>>()
    };
    let mut history_correlations = correlate(
        &history_identity(&radarr_history),
        &history_identity(&sonarr_history),
        &rdt_identifiers,
    );
    let blocked = correlation::blocked_rdt_ids(&rdt_identifiers, &qbittorrent, &transmission);
    correlation::withhold(&mut correlations, &blocked);
    correlation::withhold(&mut history_correlations, &blocked);
    let poster_associations = association::remember(
        &c,
        &rdt_identifiers,
        &correlations,
        &history_correlations,
        &radarr,
        &sonarr,
        &radarr_history,
        &sonarr_history,
        &blocked,
    )
    .await;
    Json(CenterSnapshot {
        radarr,
        sonarr,
        whisparr,
        qbittorrent,
        transmission,
        download_station: other_transfers.2,
        rdt,
        correlations,
        history_correlations,
        poster_associations,
        history: [radarr_history, sonarr_history, prowlarr_history],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn missing_metrics_are_not_zero_and_private_fields_are_not_forwarded() {
        let item: QueueItem = serde_json::from_value(json!({
            "id": 1, "title": "Example", "outputPath": "/private",
            "downloadId": "hash", "trackedDownloadState": "importPending"
        }))
        .unwrap();
        let value = serde_json::to_value(item).unwrap();
        assert!(value["size"].is_null());
        assert!(value["sizeleft"].is_null());
        assert!(value.get("outputPath").is_none());
        assert_eq!(value["trackedDownloadState"], "importPending");
    }

    #[test]
    fn invalid_metrics_are_unknown_and_wrong_types_are_rejected() {
        let mut item: QueueItem = serde_json::from_value(json!({
            "id": 1, "size": 10, "sizeleft": 11
        }))
        .unwrap();
        item.normalize();
        assert_eq!(item.size, Some(10.0));
        assert_eq!(item.sizeleft, None);
        assert!(serde_json::from_value::<QueueItem>(json!({"id": "1"})).is_err());
    }
}
