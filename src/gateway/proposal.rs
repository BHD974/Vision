//! Immutable proposals and terminal human decisions; no execution capability.
use serde::{Deserialize, Serialize};

/// Supported proposal categories, deliberately excluding destructive actions.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProposalKind {
    FilmAdd,
    SeriesAdd,
    SeerrRequest,
    LidarrArtist,
    QualityReview,
    StorageReview,
    PortainerRestart,
}

impl ProposalKind {
    fn requires_canonical_target(self) -> bool {
        matches!(
            self,
            Self::FilmAdd
                | Self::SeriesAdd
                | Self::SeerrRequest
                | Self::LidarrArtist
                | Self::PortainerRestart
        )
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProposalStatus {
    Pending,
    Approved,
    Refused,
    Expired,
    Cancelled,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ProposalInput {
    pub(crate) kind: ProposalKind,
    pub(crate) title: String,
    pub(crate) justification: String,
    pub(crate) consequences: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) target: Option<ProposalTarget>,
}

/// Only a typed external catalogue identity can be proposed, never an action URL.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ProposalTarget {
    pub(crate) media_type: String,
    pub(crate) external_id: u64,
    pub(crate) source: String,
}

impl ProposalTarget {
    fn valid_for(&self, kind: ProposalKind) -> bool {
        matches!(
            (kind, self.media_type.as_str(), self.source.as_str()),
            (ProposalKind::FilmAdd, "movie", "tmdb")
                | (ProposalKind::SeerrRequest, "movie" | "series", "tmdb")
                | (ProposalKind::SeriesAdd, "series", "tvdb")
                | (ProposalKind::LidarrArtist, "artist", "lidarr")
                | (ProposalKind::PortainerRestart, "container", "portainer")
        ) && self.external_id > 0
    }
}

impl ProposalInput {
    pub(crate) fn normalize(mut self) -> Option<Self> {
        for (field, limit) in [
            (&mut self.title, 180),
            (&mut self.justification, 1000),
            (&mut self.consequences, 1000),
        ] {
            *field = field.trim().to_owned();
            if field.is_empty()
                || field.chars().count() > limit
                || field.chars().any(char::is_control)
            {
                return None;
            }
        }
        if self
            .target
            .as_ref()
            .is_some_and(|target| !target.valid_for(self.kind))
        {
            return None;
        }
        if self.target.is_none() && self.kind.requires_canonical_target() {
            return None;
        }
        Some(self)
    }
}

/// Persisted proposal with server-owned identity and immutable content.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Proposal {
    pub(crate) id: String,
    pub(crate) origin: String,
    pub(crate) input: ProposalInput,
    pub(crate) created_at: u64,
    pub(crate) expires_at: u64,
    pub(crate) status: ProposalStatus,
    pub(crate) decided_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) execution_attempted_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) execution_request_id: Option<u64>,
}

impl Proposal {
    /// Resolves expiry even when the process was stopped at the deadline.
    pub(crate) fn expire(&mut self, now: u64) {
        if self.status == ProposalStatus::Pending && now >= self.expires_at {
            self.status = ProposalStatus::Expired;
            self.decided_at = Some(self.expires_at);
        }
    }

    /// An approved decision is usable only within the original review window.
    pub(crate) fn execution_target(&self, now: u64) -> Option<&ProposalTarget> {
        if self.input.kind != ProposalKind::SeerrRequest
            || self.execution_request_id.is_some()
            || self.execution_attempted_at.is_some()
            || self.status != ProposalStatus::Approved
            || now >= self.expires_at
            || !self
                .decided_at
                .is_some_and(|at| at <= now && at >= self.created_at)
        {
            return None;
        }
        self.input
            .target
            .as_ref()
            .filter(|target| target.valid_for(self.input.kind))
    }

    /// Allows exactly one terminal human decision, never execution.
    pub(crate) fn decide(&mut self, decision: ProposalStatus, now: u64) -> bool {
        self.expire(now);
        if self.status != ProposalStatus::Pending
            || now < self.created_at
            || !matches!(
                decision,
                ProposalStatus::Approved | ProposalStatus::Refused | ProposalStatus::Cancelled
            )
        {
            return false;
        }
        self.status = decision;
        self.decided_at = Some(now);
        true
    }
}

/// Exercises the production decision logic on disposable in-memory proposals.
pub(crate) fn diagnostic_decisions() -> [bool; 4] {
    let make = || Proposal {
        id: "diagnostic".into(),
        origin: "diagnostic".into(),
        input: ProposalInput {
            kind: ProposalKind::QualityReview,
            title: "Diagnostic".into(),
            justification: "Test".into(),
            consequences: "No execution".into(),
            target: None,
        },
        created_at: 10,
        expires_at: 20,
        status: ProposalStatus::Pending,
        decided_at: None,
        execution_attempted_at: None,
        execution_request_id: None,
    };
    let mut approved = make();
    let approval = approved.decide(ProposalStatus::Approved, 15)
        && approved.status == ProposalStatus::Approved;
    let terminal = !approved.decide(ProposalStatus::Refused, 16);
    let mut refused = make();
    let refusal =
        refused.decide(ProposalStatus::Refused, 15) && refused.status == ProposalStatus::Refused;
    let mut expired = make();
    let expiry =
        !expired.decide(ProposalStatus::Approved, 20) && expired.status == ProposalStatus::Expired;
    [approval, refusal, terminal, expiry]
}

#[cfg(test)]
#[path = "proposal_action_tests.rs"]
mod action_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn proposal() -> Proposal {
        Proposal {
            id: "id".into(),
            origin: "key".into(),
            input: ProposalInput {
                kind: ProposalKind::FilmAdd,
                title: "Film".into(),
                justification: "Suggestion".into(),
                consequences: "Aucune exécution".into(),
                target: None,
            },
            created_at: 10,
            expires_at: 20,
            status: ProposalStatus::Pending,
            decided_at: None,
            execution_attempted_at: None,
            execution_request_id: None,
        }
    }

    #[test]
    fn execution_requires_fresh_approved_typed_identity() {
        let mut item = proposal();
        item.input.target = Some(ProposalTarget {
            media_type: "movie".into(),
            external_id: 42,
            source: "tmdb".into(),
        });
        assert!(item.execution_target(15).is_none());
        assert!(item.decide(ProposalStatus::Approved, 15));
        assert!(item.execution_target(14).is_none());
        assert!(item.execution_target(15).is_none());
        item.input.kind = ProposalKind::SeerrRequest;
        assert_eq!(item.execution_target(15).unwrap().external_id, 42);
        assert!(item.execution_target(20).is_none());
        item.input.target = None;
        assert!(item.execution_target(16).is_none());
    }

    #[test]
    fn only_approved_seerr_requests_can_be_dispatched() {
        let mut item = proposal();
        item.input.target = Some(ProposalTarget {
            media_type: "movie".into(),
            external_id: 42,
            source: "tmdb".into(),
        });
        assert!(item.decide(ProposalStatus::Approved, 15));
        assert!(item.execution_target(16).is_none());
        item.input.kind = ProposalKind::SeerrRequest;
        assert_eq!(item.execution_target(16).unwrap().external_id, 42);
        item.input.kind = ProposalKind::QualityReview;
        assert!(item.execution_target(16).is_none());
    }

    #[test]
    fn attempted_proposal_cannot_authorize_another_execution_after_reload() {
        let mut item = proposal();
        item.input.target = Some(ProposalTarget {
            media_type: "movie".into(),
            external_id: 42,
            source: "tmdb".into(),
        });
        assert!(item.decide(ProposalStatus::Approved, 15));
        item.input.kind = ProposalKind::SeerrRequest;
        assert!(item.execution_target(16).is_some());
        item.execution_attempted_at = Some(16);
        let restored: Proposal =
            serde_json::from_str(&serde_json::to_string(&item).unwrap()).unwrap();
        assert!(restored.execution_target(17).is_none());
    }

    #[test]
    fn seerr_dispatch_requires_a_fresh_human_decision_and_canonical_target() {
        let mut item = proposal();
        item.input.kind = ProposalKind::SeerrRequest;
        item.input.target = Some(ProposalTarget {
            media_type: "series".into(),
            external_id: 902,
            source: "tmdb".into(),
        });
        assert!(item.execution_target(11).is_none());
        assert!(item.decide(ProposalStatus::Approved, 12));
        assert!(item.execution_target(11).is_none());
        assert_eq!(item.execution_target(12).unwrap().external_id, 902);
        assert!(item.execution_target(20).is_none());
        item.input.target.as_mut().unwrap().source = "tvdb".into();
        assert!(item.execution_target(13).is_none());
    }

    #[test]
    fn refused_cancelled_and_attempted_seerr_requests_remain_inert() {
        for status in [ProposalStatus::Refused, ProposalStatus::Cancelled] {
            let mut item = proposal();
            item.input.kind = ProposalKind::SeerrRequest;
            item.input.target = Some(ProposalTarget {
                media_type: "movie".into(),
                external_id: 42,
                source: "tmdb".into(),
            });
            assert!(item.decide(status, 15));
            assert!(item.execution_target(16).is_none());
        }
        let mut item = proposal();
        item.input.kind = ProposalKind::SeerrRequest;
        item.input.target = Some(ProposalTarget {
            media_type: "movie".into(),
            external_id: 42,
            source: "tmdb".into(),
        });
        assert!(item.decide(ProposalStatus::Approved, 15));
        item.execution_attempted_at = Some(16);
        assert!(item.execution_target(16).is_none());
        item.execution_request_id = Some(7);
        assert!(item.execution_target(16).is_none());
    }

    #[test]
    fn completed_dispatch_remains_non_replayable_after_reload() {
        let mut item = proposal();
        item.input.kind = ProposalKind::SeerrRequest;
        item.input.target = Some(ProposalTarget {
            media_type: "movie".into(),
            external_id: 42,
            source: "tmdb".into(),
        });
        assert!(item.decide(ProposalStatus::Approved, 15));
        assert!(item.execution_target(16).is_some());
        item.execution_request_id = Some(918);
        let persisted = serde_json::to_string(&item).unwrap();
        let reloaded: Proposal = serde_json::from_str(&persisted).unwrap();
        assert!(reloaded.execution_target(16).is_none());
        assert_eq!(reloaded.execution_request_id, Some(918));
        assert!(reloaded.execution_attempted_at.is_none());
    }

    #[test]
    fn decisions_are_terminal_and_expiry_wins() {
        let mut item = proposal();
        assert!(item.decide(ProposalStatus::Approved, 19));
        assert!(!item.decide(ProposalStatus::Refused, 19));
        assert_eq!(item.decided_at, Some(19));
        let mut item = proposal();
        assert!(!item.decide(ProposalStatus::Approved, 20));
        assert_eq!(item.status, ProposalStatus::Expired);
        assert_eq!(item.decided_at, Some(20));
    }

    #[test]
    fn decision_rejects_clock_rollback_before_proposal_creation() {
        let mut item = proposal();
        assert!(!item.decide(ProposalStatus::Approved, 9));
        assert_eq!(item.status, ProposalStatus::Pending);
        assert!(item.decided_at.is_none());
        assert!(item.decide(ProposalStatus::Approved, 10));
        assert_eq!(item.decided_at, Some(10));
    }

    #[test]
    fn typed_targets_reject_unknown_sources_and_conflicting_kinds() {
        let mut input = proposal().input;
        input.target = Some(ProposalTarget {
            media_type: "movie".into(),
            external_id: 123,
            source: "tmdb".into(),
        });
        assert!(input.clone().normalize().is_some());
        input.target.as_mut().unwrap().external_id = 0;
        assert!(input.clone().normalize().is_none());
        input.target.as_mut().unwrap().external_id = 123;
        input.target.as_mut().unwrap().source = "untrusted".into();
        assert!(input.clone().normalize().is_none());
        input.target.as_mut().unwrap().source = "tmdb".into();
        input.target.as_mut().unwrap().media_type = "series".into();
        assert!(input.clone().normalize().is_none());
        input.kind = ProposalKind::SeerrRequest;
        assert!(input.clone().normalize().is_some());
        input.kind = ProposalKind::QualityReview;
        assert!(input.normalize().is_none());
    }

    #[test]
    fn series_add_is_typed_and_inert() {
        let mut item = proposal();
        item.input.kind = ProposalKind::SeriesAdd;
        item.input.target = Some(ProposalTarget {
            media_type: "series".into(),
            external_id: 42,
            source: "tvdb".into(),
        });
        assert!(item.input.clone().normalize().is_some());
        assert!(item.decide(ProposalStatus::Approved, 15));
        assert!(item.execution_target(16).is_none());
    }
}
