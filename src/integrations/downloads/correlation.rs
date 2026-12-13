use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CorrelationState {
    Matched,
    Ambiguous,
    Unmatched,
    InvalidIdentity,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct QueueIdentity {
    pub(super) id: u64,
    pub(super) download_id: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RdtIdentity {
    pub(super) torrent_id: String,
    pub(super) hash: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Correlation {
    pub(super) source: &'static str,
    pub(super) queue_id: u64,
    pub(super) state: CorrelationState,
    pub(super) torrent_id: Option<String>,
}

/// Returns a canonical torrent hash, rejecting URLs, GUIDs and malformed values.
fn canonical_hash(text: &str) -> Option<String> {
    let hash = text.trim();
    if (hash.len() == 40 || hash.len() == 64) && hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        Some(hash.to_ascii_lowercase())
    } else {
        None
    }
}

/// Resolves only a unique cross-service content hash; titles and categories are never identities.
pub(super) fn correlate(
    radarr: &[QueueIdentity],
    sonarr: &[QueueIdentity],
    rdt: &[RdtIdentity],
) -> Vec<Correlation> {
    correlate_sources(&[("radarr", radarr), ("sonarr", sonarr)], rdt)
}

pub(super) fn correlate_sources(
    sources: &[(&'static str, &[QueueIdentity])],
    rdt: &[RdtIdentity],
) -> Vec<Correlation> {
    let mut by_hash: HashMap<String, Vec<&str>> = HashMap::new();
    for item in rdt {
        if let Some(hash) = item.hash.as_deref().and_then(canonical_hash) {
            by_hash
                .entry(hash)
                .or_default()
                .push(item.torrent_id.as_str());
        }
    }
    let mut result = Vec::with_capacity(sources.iter().map(|(_, items)| items.len()).sum());
    for &(source, items) in sources {
        for item in items {
            let key = item.download_id.as_deref().and_then(canonical_hash);
            let (state, torrent_id) = match key {
                None if item
                    .download_id
                    .as_deref()
                    .is_some_and(|v| !v.trim().is_empty()) =>
                {
                    (CorrelationState::InvalidIdentity, None)
                }
                None => (CorrelationState::Unmatched, None),
                Some(hash) => match by_hash.get(&hash).map(Vec::as_slice) {
                    Some([id]) => (CorrelationState::Matched, Some((*id).to_owned())),
                    Some(ids) if ids.len() > 1 => (CorrelationState::Ambiguous, None),
                    Some(_) | None => (CorrelationState::Unmatched, None),
                },
            };
            result.push(Correlation {
                source,
                queue_id: item.id,
                state,
                torrent_id,
            });
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn queue(id: u64, download_id: Option<&str>) -> QueueIdentity {
        QueueIdentity {
            id,
            download_id: download_id.map(str::to_owned),
        }
    }

    fn transfer(id: &str, hash: Option<&str>) -> RdtIdentity {
        RdtIdentity {
            torrent_id: id.into(),
            hash: hash.map(str::to_owned),
        }
    }

    #[test]
    fn case_insensitive_hash_matches_and_no_title_inference() {
        let hash = "ABCDEF0123456789ABCDEF0123456789ABCDEF01";
        let rdt_hash = hash.to_ascii_lowercase();
        let data = correlate(
            &[queue(1, Some(hash)), queue(2, None)],
            &[queue(3, Some(hash))],
            &[transfer("rdt-1", Some(&rdt_hash))],
        );
        assert_eq!(data.len(), 3);
        assert_eq!(data[0].state, CorrelationState::Matched);
        assert_eq!(data[0].torrent_id.as_deref(), Some("rdt-1"));
        assert_eq!(data[1].state, CorrelationState::Unmatched);
        assert_eq!(data[2].state, CorrelationState::Matched);
        assert_eq!(data[2].torrent_id.as_deref(), Some("rdt-1"));
        assert!(serde_json::to_value(&data[0])
            .unwrap()
            .get("downloadId")
            .is_none());
        assert_eq!(
            serde_json::to_value(&data[0]).unwrap()["state"],
            json!("matched")
        );
    }

    #[test]
    fn duplicate_torrent_hash_never_selects_a_winner() {
        let hash = "a".repeat(40);
        let data = correlate(
            &[queue(4, Some(&hash))],
            &[],
            &[transfer("one", Some(&hash)), transfer("two", Some(&hash))],
        );
        assert_eq!(data[0].state, CorrelationState::Ambiguous);
        assert_eq!(data[0].torrent_id, None);
    }

    #[test]
    fn magnets_urls_and_guid_like_ids_are_not_torrent_hashes() {
        let data = correlate(
            &[
                queue(1, Some("magnet:?xt=urn:btih:abcd")),
                queue(2, Some("abcdef12-1234-1234-1234-abcdef123456")),
                queue(3, Some("https://example.invalid/private")),
                queue(4, Some("  ")),
            ],
            &[],
            &[transfer("rdt", Some(&"a".repeat(40)))],
        );
        assert_eq!(data[0].state, CorrelationState::InvalidIdentity);
        assert_eq!(data[1].state, CorrelationState::InvalidIdentity);
        assert_eq!(data[2].state, CorrelationState::InvalidIdentity);
        assert_eq!(data[3].state, CorrelationState::Unmatched);
    }

    #[test]
    fn multiple_sonarr_episode_rows_can_share_one_physical_transfer() {
        let hash = "b".repeat(40);
        let data = correlate(
            &[],
            &[queue(5, Some(&hash)), queue(6, Some(&hash))],
            &[transfer("rdt", Some(&hash))],
        );
        assert_eq!(data.len(), 2);
        assert!(data
            .iter()
            .all(|row| row.state == CorrelationState::Matched));
    }

    #[test]
    fn whisparr_matches_only_unique_hashes() {
        let hash = "c".repeat(40);
        let items = [queue(7, Some(&hash))];
        let sources = [("whisparr", items.as_slice())];
        let data = correlate_sources(&sources, &[transfer("rdt", Some(&hash))]);
        assert_eq!(data[0].source, "whisparr");
        assert_eq!(data[0].state, CorrelationState::Matched);
        let data = correlate_sources(
            &sources,
            &[transfer("one", Some(&hash)), transfer("two", Some(&hash))],
        );
        assert_eq!(data[0].state, CorrelationState::Ambiguous);
    }

    #[test]
    fn wrong_types_are_rejected() {
        assert!(serde_json::from_value::<QueueIdentity>(json!({"id":"1"})).is_err());
        assert!(serde_json::from_value::<RdtIdentity>(json!({"torrentId":5})).is_err());
    }
}
