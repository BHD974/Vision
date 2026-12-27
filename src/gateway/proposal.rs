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
    Attested,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) seasons: Option<Vec<u64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) constraints: Option<super::release_review::Constraints>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) release: Option<super::release_review::Selection>,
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
    pub(crate) fn portainer_id(&self) -> Option<&str> {
        let id = self.media_type.strip_prefix("container:")?;
        (self.source == "portainer"
            && self.external_id > 0
            && id.len() == 64
            && id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        .then_some(id)
    }

    fn valid_for(&self, kind: ProposalKind) -> bool {
        if kind == ProposalKind::PortainerRestart {
            return self.portainer_id().is_some();
        }
        matches!(
            (kind, self.media_type.as_str(), self.source.as_str()),
            (ProposalKind::FilmAdd, "movie", "tmdb")
                | (ProposalKind::SeerrRequest, "movie" | "series", "tmdb")
                | (ProposalKind::SeriesAdd, "series", "tvdb")
                | (ProposalKind::LidarrArtist, "artist", "lidarr")
        ) && self.external_id > 0
    }
}

impl ProposalInput {
    fn seasons_valid(&self) -> bool {
        let series = self.kind == ProposalKind::SeerrRequest
            && self
                .target
                .as_ref()
                .is_some_and(|t| t.media_type == "series");
        match &self.seasons {
            Some(numbers) => {
                series
                    && (1..=100).contains(&numbers.len())
                    && numbers.iter().all(|n| (1..=9999).contains(n))
                    && numbers.windows(2).all(|pair| pair[0] < pair[1])
            }
            None => !series,
        }
    }

    pub(crate) fn normalize(mut self) -> Option<Self> {
        if !self.seasons_valid() {
            return None;
        }
        let review = self.kind == ProposalKind::QualityReview && self.target.is_none();
        if self.constraints.is_some() && self.release.is_none() {
            return None;
        }
        if self.release.is_some() && !review {
            return None;
        }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) release_attempt: Option<super::approvals::release::Attempt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) portainer_record: Option<PortainerRecord>,
}

/// Server-owned configuration binding and durable restart evidence.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct PortainerRecord {
    pub(crate) binding: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) receipt: Option<PortainerReceipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) baseline_started_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) resolution: Option<PortainerResolution>,
}

/// Observed command response, never an assertion of causation.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct PortainerReceipt {
    pub(crate) command: PortainerCommand,
    pub(crate) running: Option<bool>,
    pub(crate) health: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) started_at: Option<String>,
}

/// Explicit administrative closure based on fresh provider evidence.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct PortainerResolution {
    pub(crate) reviewed_at: u64,
    pub(crate) started_at: String,
    pub(crate) health: String,
}

/// Whether the restart request was attempted and positively accepted.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PortainerCommand {
    NotSent,
    OutcomeUnknown,
    Accepted,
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
        if !self.input.seasons_valid()
            || self.input.kind != ProposalKind::SeerrRequest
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

fn fixture() -> Proposal {
    Proposal {
        id: "diagnostic".into(),
        origin: "diagnostic".into(),
        input: ProposalInput {
            seasons: None,
            constraints: None,
            release: None,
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
        release_attempt: None,
        portainer_record: None,
    }
}

/// Exercises the production decision logic on disposable in-memory proposals.
pub(crate) fn diagnostic_decisions() -> [bool; 4] {
    let mut approved = fixture();
    let approval = approved.decide(ProposalStatus::Approved, 15)
        && approved.status == ProposalStatus::Approved;
    let terminal = !approved.decide(ProposalStatus::Refused, 16);
    let mut refused = fixture();
    let refusal =
        refused.decide(ProposalStatus::Refused, 15) && refused.status == ProposalStatus::Refused;
    let mut expired = fixture();
    let expiry =
        !expired.decide(ProposalStatus::Approved, 20) && expired.status == ProposalStatus::Expired;
    [approval, refusal, terminal, expiry]
}

#[cfg(test)]
#[path = "proposal_action_tests.rs"]
mod action_tests;

#[cfg(test)]
#[path = "proposal_tests.rs"]
mod tests;
