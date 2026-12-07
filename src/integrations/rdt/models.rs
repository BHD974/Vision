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
pub(crate) struct TorrentSummary {
    pub(crate) torrent_id: String,
    pub(crate) hash: Option<String>,
    category: Option<String>,
    title: Option<String>,
    size_bytes: Option<u64>,
    provider_progress_percent: Option<u8>,
    provider_speed_bytes_per_second: Option<u64>,
    pub(super) state: TransferState,
    completed: bool,
    has_error: bool,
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
        let has_error = self.error.as_ref().is_some_and(|s| !s.trim().is_empty());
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
                Some(99) => TransferState::Error,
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
            provider_progress_percent: self
                .rd_progress
                .and_then(|v| u8::try_from(v).ok())
                .filter(|v| *v <= 100),
            provider_speed_bytes_per_second: self.rd_speed.and_then(|v| u64::try_from(v).ok()),
            state,
            completed,
            has_error,
            manual_import_only,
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
