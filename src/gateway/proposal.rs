//! Immutable proposals and terminal human decisions; no execution capability.
use serde::{Deserialize, Serialize};

/// Supported proposal categories, deliberately excluding destructive actions.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProposalKind {
    FilmAdd,
    SeerrRequest,
    LidarrArtist,
    QualityReview,
    StorageReview,
    PortainerRestart,
}

/// A proposal's lifecycle, independent of any integration mutation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProposalStatus {
    Pending,
    Approved,
    Refused,
    Expired,
    Cancelled,
}

/// Validated input; the server supplies origin and timestamps.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct ProposalInput {
    pub(crate) kind: ProposalKind,
    pub(crate) title: String,
    pub(crate) justification: String,
    pub(crate) consequences: String,
}

impl ProposalInput {
    /// Rejects empty, oversized and control-character-containing text.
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
}

impl Proposal {
    /// Resolves expiry even when the process was stopped at the deadline.
    pub(crate) fn expire(&mut self, now: u64) {
        if self.status == ProposalStatus::Pending && now >= self.expires_at {
            self.status = ProposalStatus::Expired;
            self.decided_at = Some(self.expires_at);
        }
    }

    /// Allows exactly one terminal human decision, never execution.
    pub(crate) fn decide(&mut self, decision: ProposalStatus, now: u64) -> bool {
        self.expire(now);
        if self.status != ProposalStatus::Pending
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
        },
        created_at: 10,
        expires_at: 20,
        status: ProposalStatus::Pending,
        decided_at: None,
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
            },
            created_at: 10,
            expires_at: 20,
            status: ProposalStatus::Pending,
            decided_at: None,
        }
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
    fn input_is_bounded_and_destructive_kinds_are_rejected() {
        let mut input = proposal().input;
        input.title = "  Film  ".into();
        assert_eq!(input.clone().normalize().unwrap().title, "Film");
        input.title = "Film\nInjected".into();
        assert!(input.normalize().is_none());
        assert!(serde_json::from_str::<ProposalKind>("\"delete\"").is_err());
    }
}
