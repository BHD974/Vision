use super::{
    correlation::{Correlation, CorrelationState, RdtIdentity},
    history::History,
    QueueSnapshot, Shared,
};
use serde::{Deserialize, Serialize};

const MAX_ASSOCIATIONS: usize = 10000;

/// Verified media identity scoped to a native transfer and its hash.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Association {
    torrent_id: String,
    #[serde(skip_serializing)]
    hash: String,
    source: String,
    media_id: u64,
}

#[derive(Clone, Deserialize, Serialize)]
struct Stored {
    torrent_id: String,
    hash: String,
    source: String,
    media_id: u64,
}

fn merge(stored: &mut Vec<Stored>, current: &[RdtIdentity], links: &[Association]) {
    for link in links {
        if !stored.iter().any(|x| {
            x.torrent_id == link.torrent_id
                && x.hash == link.hash
                && x.source == link.source
                && x.media_id == link.media_id
        }) {
            stored.push(Stored {
                torrent_id: link.torrent_id.clone(),
                hash: link.hash.clone(),
                source: link.source.clone(),
                media_id: link.media_id,
            });
        }
    }
    if stored.len() > MAX_ASSOCIATIONS {
        stored.retain(|x| {
            current
                .iter()
                .any(|r| r.torrent_id == x.torrent_id && r.hash.as_deref() == Some(&x.hash))
        });
    }
}

fn visible(stored: &[Stored], current: &[RdtIdentity]) -> Vec<Association> {
    stored
        .iter()
        .filter(|x| {
            current
                .iter()
                .any(|r| r.torrent_id == x.torrent_id && r.hash.as_deref() == Some(&x.hash))
                && current
                    .iter()
                    .filter(|r| r.hash.as_deref() == Some(&x.hash))
                    .count()
                    == 1
        })
        .map(|x| Association {
            torrent_id: x.torrent_id.clone(),
            hash: x.hash.clone(),
            source: x.source.clone(),
            media_id: x.media_id,
        })
        .collect()
}

/// Stores only verified identities in ArrManager configuration, never media files.
#[allow(clippy::too_many_arguments)]
pub(super) async fn remember(
    c: &Shared,
    current: &[RdtIdentity],
    queue_links: &[Correlation],
    history_links: &[Correlation],
    radarr: &QueueSnapshot,
    sonarr: &QueueSnapshot,
    rh: &History,
    sh: &History,
) -> Vec<Association> {
    let mut links = Vec::new();
    for (correlations, historical) in [(queue_links, false), (history_links, true)] {
        for link in correlations {
            if link.state != CorrelationState::Matched {
                continue;
            }
            let Some(id) = &link.torrent_id else {
                continue;
            };
            let Some(hash) = current
                .iter()
                .find(|r| &r.torrent_id == id)
                .and_then(|r| r.hash.clone())
            else {
                continue;
            };
            let media = match (link.source, historical) {
                ("radarr", false) => radarr
                    .items
                    .iter()
                    .find(|x| x.id == link.queue_id)
                    .and_then(|x| x.movie_id),
                ("sonarr", false) => sonarr
                    .items
                    .iter()
                    .find(|x| x.id == link.queue_id)
                    .and_then(|x| x.series_id),
                ("radarr", true) => rh
                    .items
                    .iter()
                    .find(|x| x.id == link.queue_id)
                    .and_then(|x| x.movie_id),
                ("sonarr", true) => sh
                    .items
                    .iter()
                    .find(|x| x.id == link.queue_id)
                    .and_then(|x| x.series_id),
                _ => None,
            };
            if let Some(media_id) = media.filter(|x| *x > 0) {
                links.push(Association {
                    torrent_id: id.clone(),
                    hash,
                    source: link.source.into(),
                    media_id,
                });
            }
        }
    }
    // Serialize updates with the existing RDT settings lock; no network calls occur here.
    let _guard = c.rdt.write().await;
    let file = crate::storage::json_file::JsonFile::<Vec<Stored>>::new(
        c.rdt_file.with_file_name("download-associations.json"),
    );
    let mut stored = match file.load_or_default().await {
        Ok(value) => value,
        Err(_) => {
            tracing::warn!("Download association store unreadable");
            return links;
        }
    };
    merge(&mut stored, current, &links);
    if stored.len() <= MAX_ASSOCIATIONS {
        if file.save(&stored).await.is_err() {
            tracing::warn!("Download association store write failed");
        }
    } else {
        tracing::warn!("Download association store limit reached");
    }
    visible(&stored, current)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persisted_identity_requires_same_transfer_and_unique_hash() {
        let hash = "a".repeat(40);
        let current = vec![RdtIdentity {
            torrent_id: "one".into(),
            hash: Some(hash.clone()),
        }];
        let mut stored = Vec::new();
        merge(
            &mut stored,
            &current,
            &[Association {
                torrent_id: "one".into(),
                hash: hash.clone(),
                source: "radarr".into(),
                media_id: 7,
            }],
        );
        assert_eq!(visible(&stored, &current).len(), 1);
        assert!(visible(
            &stored,
            &[RdtIdentity {
                torrent_id: "two".into(),
                hash: Some(hash.clone())
            }]
        )
        .is_empty());
        let mut duplicate = current;
        duplicate.push(RdtIdentity {
            torrent_id: "two".into(),
            hash: Some(hash),
        });
        assert!(visible(&stored, &duplicate).is_empty());
    }
}
