use super::{
    correlation::{native_id_counts, Correlation, CorrelationState, RdtIdentity},
    history::History,
    QueueSnapshot, Shared,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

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
    let mut existing: HashSet<(String, String, String, u64)> = stored
        .iter()
        .map(|x| {
            (
                x.torrent_id.clone(),
                x.hash.clone(),
                x.source.clone(),
                x.media_id,
            )
        })
        .collect();
    for link in links {
        let identity = (
            link.torrent_id.clone(),
            link.hash.clone(),
            link.source.clone(),
            link.media_id,
        );
        if existing.insert(identity.clone()) {
            stored.push(Stored {
                torrent_id: identity.0,
                hash: identity.1,
                source: identity.2,
                media_id: identity.3,
            });
        }
    }
    if stored.len() > MAX_ASSOCIATIONS {
        let active: HashSet<(&str, &str)> = current
            .iter()
            .filter_map(|r| r.hash.as_deref().map(|hash| (r.torrent_id.as_str(), hash)))
            .collect();
        stored.retain(|x| active.contains(&(x.torrent_id.as_str(), x.hash.as_str())));
    }
}

fn visible(
    stored: &[Stored],
    current: &[RdtIdentity],
    blocked: &HashSet<&str>,
) -> Vec<Association> {
    let native_counts = native_id_counts(current);
    let active: HashSet<(&str, &str)> = current
        .iter()
        .filter_map(|r| r.hash.as_deref().map(|hash| (r.torrent_id.as_str(), hash)))
        .collect();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for hash in current.iter().filter_map(|r| r.hash.as_deref()) {
        *counts.entry(hash).or_default() += 1;
    }
    stored
        .iter()
        .filter(|x| {
            active.contains(&(x.torrent_id.as_str(), x.hash.as_str()))
                && counts.get(x.hash.as_str()) == Some(&1)
                && !blocked.contains(x.torrent_id.as_str())
                && !x.torrent_id.is_empty()
                && native_counts.get(x.torrent_id.as_str()) == Some(&1)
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
    blocked: &HashSet<&str>,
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
            if blocked.contains(id.as_str()) {
                continue;
            }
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
    visible(&stored, current, blocked)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indexed_associations_deduplicate_and_preserve_unique_identity() {
        let hash_a = "a".repeat(40);
        let hash_b = "b".repeat(40);
        let current = vec![
            RdtIdentity {
                torrent_id: "one".into(),
                hash: Some(hash_a.clone()),
            },
            RdtIdentity {
                torrent_id: "two".into(),
                hash: Some(hash_b.clone()),
            },
        ];
        let links = vec![
            Association {
                torrent_id: "one".into(),
                hash: hash_a.clone(),
                source: "radarr".into(),
                media_id: 7,
            },
            Association {
                torrent_id: "two".into(),
                hash: hash_b.clone(),
                source: "sonarr".into(),
                media_id: 8,
            },
        ];
        let mut stored = Vec::new();
        merge(&mut stored, &current, &links);
        merge(&mut stored, &current, &links);
        assert_eq!(stored.len(), 2);
        assert_eq!(visible(&stored, &current, &HashSet::new()).len(), 2);
        let duplicate_hash = vec![
            current[0].clone(),
            RdtIdentity {
                torrent_id: "three".into(),
                hash: Some(hash_a),
            },
            current[1].clone(),
        ];
        let matches = visible(&stored, &duplicate_hash, &HashSet::new());
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].torrent_id, "two");
    }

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
        assert_eq!(visible(&stored, &current, &HashSet::new()).len(), 1);
        assert!(visible(
            &stored,
            &[RdtIdentity {
                torrent_id: "two".into(),
                hash: Some(hash.clone())
            }],
            &HashSet::new()
        )
        .is_empty());
        let blocked = HashSet::from(["one"]);
        assert!(visible(&stored, &current, &blocked).is_empty());
        assert_eq!(stored.len(), 1);
        assert_eq!(visible(&stored, &current, &HashSet::new()).len(), 1);
        let mut repeated_id = current.clone();
        repeated_id.push(RdtIdentity {
            torrent_id: "one".into(),
            hash: Some("b".repeat(40)),
        });
        assert!(visible(&stored, &repeated_id, &HashSet::new()).is_empty());
        let mut duplicate = current;
        duplicate.push(RdtIdentity {
            torrent_id: "two".into(),
            hash: Some(hash),
        });
        assert!(visible(&stored, &duplicate, &HashSet::new()).is_empty());
    }
}
