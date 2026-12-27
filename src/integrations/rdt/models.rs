use serde::{Deserialize, Serialize};

const MAX_TITLE_LENGTH: usize = 1024;
const MAX_CATEGORY_LENGTH: usize = 128;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RawTorrent {
    torrent_id: String,
    #[serde(default)]
    hash: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    rd_name: Option<String>,
    #[serde(default)]
    rd_size: Option<i64>,
    #[serde(default)]
    rd_progress: Option<i64>,
    #[serde(default)]
    rd_speed: Option<i64>,
    #[serde(default)]
    rd_status: Option<i64>,
    #[serde(default)]
    completed: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// Native RDT-Client status, not inferred from Sonarr or qBittorrent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum TransferState {
    Queued,
    Processing,
    WaitingForFiles,
    Downloading,
    Finished,
    Uploading,
    Error,
    Unknown,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Coverage {
    NotRequested,
    Unknown,
    Partial,
    Available,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TorrentSummary {
    pub(crate) torrent_id: String,
    pub(crate) hash: Option<String>,
    category: Option<String>,
    title: Option<String>,
    size_bytes: Option<u64>,
    provider_progress_invalid: bool,
    provider_speed_invalid: bool,
    provider_progress_percent: Option<u8>,
    provider_speed_bytes_per_second: Option<u64>,
    pub(super) state: TransferState,
    completed: bool,
    has_error: bool,
    pub(super) local_coverage: Coverage,
    pub(super) local_transfer: Option<LocalTransfer>,
    manual_import_only: bool,
}

impl RawTorrent {
    pub(super) fn safe_summary(self) -> Option<TorrentSummary> {
        if self.torrent_id.len() != 36
            || !self
                .torrent_id
                .bytes()
                .all(|c| c.is_ascii_hexdigit() || c == b'-')
        {
            return None;
        }
        let has_error =
            self.rd_status == Some(99) || self.error.as_ref().is_some_and(|s| !s.trim().is_empty());
        let completed = self.completed.is_some();
        let state = if has_error {
            TransferState::Error
        } else if completed {
            TransferState::Finished
        } else {
            match self.rd_status {
                Some(0) => TransferState::Queued,
                Some(1) => TransferState::Processing,
                Some(2) => TransferState::WaitingForFiles,
                Some(3) => TransferState::Downloading,
                Some(4) => TransferState::Finished,
                Some(5) => TransferState::Uploading,
                Some(_) | None => TransferState::Unknown,
            }
        };
        let manual_import_only = self.category.as_deref() == Some("special");
        Some(TorrentSummary {
            torrent_id: self.torrent_id,
            hash: self
                .hash
                .filter(|h| {
                    (h.len() == 40 || h.len() == 64) && h.bytes().all(|b| b.is_ascii_hexdigit())
                })
                .map(|h| h.to_ascii_lowercase()),
            category: self.category.filter(|v| v.len() <= MAX_CATEGORY_LENGTH),
            title: self.rd_name.filter(|v| v.len() <= MAX_TITLE_LENGTH),
            size_bytes: self.rd_size.and_then(|v| u64::try_from(v).ok()),
            provider_progress_invalid: self.rd_progress.is_some_and(|p| !(0..=100).contains(&p)),
            provider_speed_invalid: self.rd_speed.is_some_and(|s| s < 0),
            provider_progress_percent: self
                .rd_progress
                .and_then(|v| u8::try_from(v).ok())
                .filter(|v| *v <= 100),
            provider_speed_bytes_per_second: self.rd_speed.and_then(|v| u64::try_from(v).ok()),
            state,
            completed,
            has_error,
            local_coverage: Coverage::NotRequested,
            local_transfer: None,
            manual_import_only,
        })
    }
}

const MAX_DETAIL_DOWNLOADS: usize = 20_000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TransferDetail {
    pub(super) torrent_id: String,
    downloads_count: usize,
    downloads: Vec<LocalDownload>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalDownload {
    torrent_id: Option<String>,
    download_id: String,
    bytes_total: u64,
    bytes_done: u64,
    speed: u64,
    download_started: Option<String>,
    download_finished: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LocalTransfer {
    size_bytes: u64,
    downloaded_bytes: u64,
    speed_bytes_per_second: u64,
    estimated_seconds_remaining: Option<u64>,
}

impl TransferDetail {
    pub(super) fn summarize(self, expected_id: &str) -> Option<LocalTransfer> {
        if self.torrent_id != expected_id
            || self.downloads.is_empty()
            || self.downloads.len() != self.downloads_count
            || self.downloads.len() > MAX_DETAIL_DOWNLOADS
        {
            return None;
        }
        let mut seen = std::collections::HashSet::new();
        let (mut total, mut done, mut speed) = (0u64, 0u64, 0u64);
        for item in self.downloads {
            if item.download_id.trim().is_empty()
                || item.download_id.trim() != item.download_id
                || item
                    .torrent_id
                    .as_deref()
                    .is_some_and(|id| id != expected_id)
                || !seen.insert(item.download_id.to_ascii_lowercase())
                || item.bytes_total == 0
                || item.bytes_done > item.bytes_total
            {
                return None;
            }
            total = total.checked_add(item.bytes_total)?;
            done = done.checked_add(item.bytes_done)?;
            if item.download_started.is_some() && item.download_finished.is_none() {
                speed = speed.checked_add(item.speed)?;
            }
        }
        Some(LocalTransfer {
            size_bytes: total,
            downloaded_bytes: done,
            speed_bytes_per_second: speed,
            estimated_seconds_remaining: (speed > 0 && done < total)
                .then(|| (total - done).div_ceil(speed)),
        })
    }
}

/// Allowlisted response containing native RDT-Client transfers.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TorrentList {
    pub(super) source: &'static str,
    pub(super) items: Vec<TorrentSummary>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn local_transfer_requires_complete_consistent_counters() {
        let mut input = json!({
            "torrentId": "example",
            "downloadsCount": 1,
            "downloads": [{
                "downloadId": "one", "bytesTotal": 100, "bytesDone": 40,
                "speed": 10, "downloadStarted": "2026-01-01"
            }]
        });
        let detail: TransferDetail = serde_json::from_value(input.clone()).unwrap();
        let summary = detail.summarize("example").unwrap();
        assert_eq!(summary.downloaded_bytes, 40);
        assert_eq!(summary.estimated_seconds_remaining, Some(6));
        input["downloads"][0]["torrentId"] = json!("foreign");
        let detail: TransferDetail = serde_json::from_value(input.clone()).unwrap();
        assert!(detail.summarize("example").is_none());
        input["downloads"][0]["torrentId"] = json!("example");
        input["downloadsCount"] = json!(2);
        let detail: TransferDetail = serde_json::from_value(input.clone()).unwrap();
        assert!(detail.summarize("example").is_none());
        let row = input["downloads"][0].clone();
        input["downloads"] = json!([row, row]);
        input["downloads"][1]["downloadId"] = json!("ONE");
        let detail: TransferDetail = serde_json::from_value(input).unwrap();
        assert!(detail.summarize("example").is_none());
    }

    #[test]
    fn native_error_status_takes_precedence_over_completion() {
        let raw: RawTorrent = serde_json::from_value(json!({
            "torrentId": "12345678-1234-1234-1234-123456789abc",
            "rdStatus": 99,
            "completed": "2026-01-01"
        }))
        .unwrap();
        let summary = raw.safe_summary().unwrap();
        assert_eq!(summary.state, TransferState::Error);
        assert!(summary.has_error);
    }
}
