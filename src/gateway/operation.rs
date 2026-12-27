//! Typed operation contracts, independent of transport and authorization.

use serde::{Deserialize, Serialize};

/// Exact operational intent; parsing never grants permission to dispatch.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Operation {
    FilmAdd {
        tmdb_id: u64,
        root_folder_id: u64,
        quality_profile_id: u64,
        monitored: bool,
    },
    SeriesAdd {
        tvdb_id: u64,
        root_folder_id: u64,
        quality_profile_id: u64,
        series_type: SeriesType,
        seasons: Vec<u32>,
    },
    ArtistAdd {
        musicbrainz_id: String,
        root_folder_id: u64,
        quality_profile_id: u64,
        metadata_profile_id: u64,
    },
    MovieRequest {
        tmdb_id: u64,
        account_id: u64,
        destination_id: u64,
        root_folder: String,
        is_4k: bool,
    },
    SeriesRequest {
        tmdb_id: u64,
        account_id: u64,
        destination_id: u64,
        root_folder: String,
        is_4k: bool,
        seasons: Vec<u32>,
    },
    ReleaseGrab {
        selection: super::release_review::Selection,
        accept_profile_score: bool,
    },
    MovieGrab {
        movie_id: u64,
        indexer_id: u64,
        release_guid: String,
    },
    EpisodeGrab {
        series_id: u64,
        episode_id: u64,
        indexer_id: u64,
        release_guid: String,
    },
    ContainerControl {
        action: crate::app::diagnostics::portainer::Action,
        environment_id: u64,
        container_id: String,
    },
    ContainerRestart {
        environment_id: u64,
        container_id: String,
    },
}

/// Explicit series classification, never inferred from an assistant title.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SeriesType {
    Standard,
    Anime,
    Daily,
}

fn valid_seasons(seasons: &[u32]) -> bool {
    !seasons.is_empty() && seasons.len() <= 100 && seasons.windows(2).all(|pair| pair[0] < pair[1])
}

fn valid_opaque_id(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

fn valid_musicbrainz_id(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
        && value != "00000000-0000-0000-0000-000000000000"
}

impl Operation {
    /// Maps only owner-approved operation categories to explicit delegation scopes.
    pub(super) fn delegation_scope(&self) -> Option<&'static str> {
        match self {
            Self::FilmAdd { .. } => Some("execute_radarr_add"),
            Self::SeriesAdd { .. } => Some("execute_sonarr_add"),
            Self::ArtistAdd { .. } => Some("execute_lidarr_add"),
            Self::MovieRequest { .. } | Self::SeriesRequest { .. } => Some("execute_seerr_request"),
            Self::ContainerControl { .. } => None,
            Self::ReleaseGrab { .. } => Some("execute_arr_grab"),
            Self::MovieGrab { .. } | Self::EpisodeGrab { .. } | Self::ContainerRestart { .. } => {
                None
            }
        }
    }

    /// Requires valid intent and an explicit operation-specific grant.
    #[cfg(test)]
    fn permits_delegation(&self, scopes: &[String]) -> bool {
        self.valid()
            && self
                .delegation_scope()
                .is_some_and(|required| scopes.iter().any(|scope| scope == required))
    }

    /// Identifies overlapping requests independently of assistant identity.
    #[cfg(test)]
    fn conflicts_with(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::FilmAdd { tmdb_id: a, .. }, Self::FilmAdd { tmdb_id: b, .. })
            | (Self::MovieRequest { tmdb_id: a, .. }, Self::MovieRequest { tmdb_id: b, .. }) => {
                a == b
            }
            (Self::SeriesAdd { tvdb_id: a, .. }, Self::SeriesAdd { tvdb_id: b, .. }) => a == b,
            (
                Self::ArtistAdd {
                    musicbrainz_id: a, ..
                },
                Self::ArtistAdd {
                    musicbrainz_id: b, ..
                },
            ) => a.eq_ignore_ascii_case(b),
            (
                Self::SeriesRequest {
                    tmdb_id: a,
                    seasons: sa,
                    ..
                },
                Self::SeriesRequest {
                    tmdb_id: b,
                    seasons: sb,
                    ..
                },
            ) => a == b && sa.iter().any(|season| sb.contains(season)),
            _ => self == other,
        }
    }

    /// Checks structural constraints only; upstream identity must be revalidated.
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::FilmAdd {
                tmdb_id,
                root_folder_id,
                quality_profile_id,
                ..
            } => *tmdb_id > 0 && *root_folder_id > 0 && *quality_profile_id > 0,
            Self::SeriesAdd {
                tvdb_id,
                root_folder_id,
                quality_profile_id,
                seasons,
                ..
            } => {
                *tvdb_id > 0
                    && *root_folder_id > 0
                    && *quality_profile_id > 0
                    && valid_seasons(seasons)
            }
            Self::ArtistAdd {
                musicbrainz_id,
                root_folder_id,
                quality_profile_id,
                metadata_profile_id,
            } => {
                valid_musicbrainz_id(musicbrainz_id)
                    && *root_folder_id > 0
                    && *quality_profile_id > 0
                    && *metadata_profile_id > 0
            }
            Self::MovieRequest {
                tmdb_id,
                account_id,
                root_folder,
                ..
            } => *tmdb_id > 0 && *account_id > 0 && valid_opaque_id(root_folder, 2048),
            Self::SeriesRequest {
                tmdb_id,
                account_id,
                root_folder,
                seasons,
                ..
            } => {
                *tmdb_id > 0
                    && *account_id > 0
                    && valid_opaque_id(root_folder, 2048)
                    && valid_seasons(seasons)
                    && seasons[0] > 0
            }
            Self::ReleaseGrab { selection, .. } => selection.valid(),
            Self::MovieGrab {
                movie_id,
                indexer_id,
                release_guid,
            } => *movie_id > 0 && *indexer_id > 0 && valid_opaque_id(release_guid, 2048),
            Self::EpisodeGrab {
                series_id,
                episode_id,
                indexer_id,
                release_guid,
            } => {
                *series_id > 0
                    && *episode_id > 0
                    && *indexer_id > 0
                    && valid_opaque_id(release_guid, 2048)
            }
            Self::ContainerControl {
                environment_id,
                container_id,
                ..
            }
            | Self::ContainerRestart {
                environment_id,
                container_id,
            } => {
                *environment_id > 0
                    && container_id.len() == 64
                    && container_id.bytes().all(|byte| byte.is_ascii_hexdigit())
            }
        }
    }
}

#[cfg(test)]
#[path = "operation_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "operation_ledger.rs"]
mod ledger;

#[cfg(test)]
mod confirmation {
    use super::*;

    const LIFETIME: u64 = 300;

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Challenge {
        operation: Operation,
        origin: String,
        credential: String,
        created_at: u64,
        expires_at: u64,
        consumed: bool,
    }

    impl Challenge {
        fn prepare(
            operation: Operation,
            origin: String,
            credential: String,
            scopes: &[String],
            now: u64,
        ) -> Option<Self> {
            if !operation.permits_delegation(scopes) || origin.is_empty() || credential.is_empty() {
                return None;
            }
            Some(Self {
                operation,
                origin,
                credential,
                created_at: now,
                expires_at: now.checked_add(LIFETIME)?,
                consumed: false,
            })
        }

        fn consume(
            &mut self,
            operation: &Operation,
            origin: &str,
            credential: &str,
            scopes: &[String],
            confirmed: bool,
            now: u64,
        ) -> bool {
            if self.consumed
                || !confirmed
                || now < self.created_at
                || self.created_at.checked_add(LIFETIME) != Some(self.expires_at)
                || now >= self.expires_at
                || &self.operation != operation
                || self.origin != origin
                || self.credential != credential
                || !operation.permits_delegation(scopes)
            {
                return false;
            }
            self.consumed = true;
            true
        }
    }

    #[tokio::test]
    async fn consumed_confirmation_survives_disk_reload() {
        let dir = std::env::temp_dir().join(format!(
            "vision-confirmation-{}",
            aes_gcm::aead::rand_core::RngCore::next_u64(&mut aes_gcm::aead::OsRng)
        ));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("confirmation.json");
        let file = crate::storage::json_file::JsonFile::<Vec<Challenge>>::new(path.clone());
        let operation = Operation::FilmAdd {
            tmdb_id: 42,
            root_folder_id: 1,
            quality_profile_id: 2,
            monitored: true,
        };
        let scopes = vec!["execute_radarr_add".into()];
        let challenge =
            Challenge::prepare(operation.clone(), "a".into(), "key".into(), &scopes, 100).unwrap();
        file.save(&vec![challenge]).await.unwrap();
        let mut records = file.load_or_default().await.unwrap();
        assert!(records[0].consume(&operation, "a", "key", &scopes, true, 101));
        file.save(&records).await.unwrap();
        let restored = crate::storage::json_file::JsonFile::<Vec<Challenge>>::new(path);
        let mut records = restored.load_or_default().await.unwrap();
        assert!(!records[0].consume(&operation, "a", "key", &scopes, true, 102));
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[test]
    fn confirmation_requires_exact_intent_current_grant_and_same_credential() {
        let operation = Operation::FilmAdd {
            tmdb_id: 42,
            root_folder_id: 1,
            quality_profile_id: 2,
            monitored: true,
        };
        let scopes = vec!["execute_radarr_add".into()];
        let mut challenge =
            Challenge::prepare(operation.clone(), "a".into(), "key".into(), &scopes, 100).unwrap();
        let changed = Operation::FilmAdd {
            tmdb_id: 42,
            root_folder_id: 1,
            quality_profile_id: 3,
            monitored: true,
        };
        assert!(!challenge.consume(&changed, "a", "key", &scopes, true, 101));
        assert!(!challenge.consume(&operation, "b", "key", &scopes, true, 101));
        assert!(!challenge.consume(&operation, "a", "rotated", &scopes, true, 101));
        assert!(!challenge.consume(&operation, "a", "key", &[], true, 101));
        assert!(!challenge.consume(&operation, "a", "key", &scopes, false, 101));
        assert!(!challenge.consume(&operation, "a", "key", &scopes, true, 400));
        assert!(!challenge.consume(&operation, "a", "key", &scopes, true, 99));
        assert!(challenge.consume(&operation, "a", "key", &scopes, true, 399));
        let saved = serde_json::to_string(&challenge).unwrap();
        let mut challenge: Challenge = serde_json::from_str(&saved).unwrap();
        assert!(!challenge.consume(&operation, "a", "key", &scopes, true, 399));
    }
}
