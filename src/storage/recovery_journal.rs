//! Bounded metadata-only job journal. Never stores credentials or payloads.
use super::{valid_selection, Destination, Receipt, Source};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io};

pub(super) const MAX_JOBS: usize = 1024;
const JOURNAL: &str = "recovery-jobs.json";

#[path = "recovery_journal_persistence.rs"]
mod persistence;
const MAX_PACKAGE_BYTES: usize = 176 * 1024 * 1024;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Dispatch {
    sha256: String,
    bytes: usize,
    #[serde(default)]
    repository_id: Option<String>,
    #[serde(default)]
    request_tagged: bool,
}

impl Dispatch {
    fn valid(&self) -> bool {
        (!self.request_tagged || self.repository_id.is_some())
            && valid_id(&self.sha256, 64)
            && (1..=MAX_PACKAGE_BYTES).contains(&self.bytes)
            && self
                .repository_id
                .as_ref()
                .is_none_or(|id| valid_id(id, 64))
    }

    fn matches(&self, evidence: &Evidence) -> bool {
        self.sha256 == evidence.sha256
            && self.bytes == evidence.bytes
            && self.repository_id == evidence.repository_id
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Phase {
    Accepted,
    Transferring,
    Failed,
    Uncertain,
    ClosedUnverified,
    Verified,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum CloseReason {
    SnapshotUnavailable,
    EvidenceMismatch,
    RepositoryUnavailable,
    OperatorAbandoned,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Closure {
    reason: CloseReason,
    closed_at: u64,
    closed_by: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Evidence {
    snapshot_id: String,
    sha256: String,
    bytes: usize,
    #[serde(default)]
    repository_id: Option<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Job {
    pub(super) id: String,
    pub(super) sources: Vec<Source>,
    phase: Phase,
    created_at: u64,
    updated_at: u64,
    receipt: Option<Evidence>,
    // Missing destination identifies a legacy CP48 record without dispatch evidence.
    #[serde(default)]
    destination: Option<Destination>,
    #[serde(default)]
    pub(super) expected_repository_id: Option<String>,
    #[serde(default)]
    dispatch: Option<Dispatch>,
    #[serde(default)]
    closure: Option<Closure>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Journal {
    schema: u8,
    pub(super) jobs: Vec<Job>,
}

impl Default for Journal {
    fn default() -> Self {
        Self {
            schema: 1,
            jobs: Vec::new(),
        }
    }
}

pub(super) fn valid_id(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Recovery journal invalid")
}

fn now() -> u64 {
    crate::security::session::now()
}

impl Job {
    pub(super) fn new(
        id: String,
        sources: Vec<Source>,
        destination: Destination,
        expected_repository_id: Option<String>,
    ) -> Self {
        let time = now();
        Self {
            id,
            sources,
            phase: Phase::Accepted,
            created_at: time,
            updated_at: time,
            receipt: None,
            destination: Some(destination),
            expected_repository_id,
            dispatch: None,
            closure: None,
        }
    }
    pub(super) fn destination(&self) -> Destination {
        self.destination.unwrap_or_default()
    }
    pub(super) fn reconciliation_binding(&self) -> Option<(&str, &str, usize)> {
        if self.phase != Phase::Uncertain {
            return None;
        }
        let dispatch = self.dispatch.as_ref()?;
        Some((
            dispatch.repository_id.as_deref()?,
            &dispatch.sha256,
            dispatch.bytes,
        ))
    }
    pub(super) fn restore_binding(&self) -> Option<(&str, &str, &str, usize)> {
        let receipt = self.receipt.as_ref()?;
        let dispatch = self.dispatch.as_ref()?;
        if self.phase != Phase::Verified || !dispatch.matches(receipt) {
            return None;
        }
        Some((
            receipt.repository_id.as_deref()?,
            &receipt.snapshot_id,
            &receipt.sha256,
            receipt.bytes,
        ))
    }
    pub(super) fn request_tagged(&self) -> bool {
        self.dispatch
            .as_ref()
            .is_some_and(|dispatch| dispatch.request_tagged)
    }
    fn dispatch_valid(&self) -> bool {
        match (self.destination, self.phase, &self.dispatch) {
            (None, _, None) => true,
            (Some(_), Phase::Accepted | Phase::Failed, None) => true,
            (
                Some(_),
                Phase::Transferring | Phase::Uncertain | Phase::ClosedUnverified | Phase::Verified,
                Some(dispatch),
            ) => {
                dispatch.valid()
                    && (self.expected_repository_id.is_none()
                        || self.expected_repository_id == dispatch.repository_id)
                    && self
                        .receipt
                        .as_ref()
                        .is_none_or(|receipt| dispatch.matches(receipt))
            }
            _ => false,
        }
    }
    fn valid(&self) -> bool {
        self.dispatch_valid()
            && self
                .expected_repository_id
                .as_ref()
                .is_none_or(|id| valid_id(id, 64) && self.destination.is_some())
            && match (&self.phase, &self.closure) {
                (Phase::ClosedUnverified, Some(closure)) => {
                    closure.closed_at == self.updated_at
                        && closure.closed_by == "registeredAdministrator"
                }
                (Phase::ClosedUnverified, None) | (_, Some(_)) => false,
                (_, None) => true,
            }
            && valid_id(&self.id, 32)
            && valid_selection(&self.sources)
            && self.updated_at >= self.created_at
            && match (&self.phase, &self.receipt) {
                (Phase::Verified, Some(evidence)) => {
                    valid_id(&evidence.snapshot_id, 64)
                        && valid_id(&evidence.sha256, 64)
                        && (1..=MAX_PACKAGE_BYTES).contains(&evidence.bytes)
                        && evidence
                            .repository_id
                            .as_ref()
                            .is_none_or(|id| valid_id(id, 64))
                }
                (Phase::Verified, None) | (_, Some(_)) => false,
                (_, None) => true,
            }
    }
}

impl Journal {
    fn valid(&self) -> bool {
        let ids: BTreeSet<_> = self.jobs.iter().map(|job| &job.id).collect();
        self.schema == 1
            && self.jobs.len() <= MAX_JOBS
            && ids.len() == self.jobs.len()
            && self.jobs.iter().all(Job::valid)
            && self
                .jobs
                .iter()
                .filter(|job| {
                    matches!(
                        job.phase,
                        Phase::Accepted | Phase::Transferring | Phase::Uncertain
                    )
                })
                .count()
                <= 1
    }

    pub(super) fn find(&self, id: &str) -> Option<&Job> {
        self.jobs.iter().find(|job| job.id == id)
    }

    pub(super) fn full(&self) -> bool {
        self.jobs.len() >= MAX_JOBS
    }

    pub(super) fn blocked(&self) -> bool {
        self.jobs.iter().any(|job| {
            matches!(
                job.phase,
                Phase::Accepted | Phase::Transferring | Phase::Uncertain
            )
        })
    }

    pub(super) fn reconciliation_required(&self) -> bool {
        self.jobs.iter().any(|job| job.phase == Phase::Uncertain)
    }

    // Only called while no live attempt owns the process-local slot.
    pub(super) fn interrupted(&mut self) -> bool {
        let mut changed = false;
        for job in &mut self.jobs {
            let next = match job.phase {
                Phase::Accepted => Phase::Failed,
                Phase::Transferring => Phase::Uncertain,
                _ => continue,
            };
            job.phase = next;
            job.updated_at = now().max(job.updated_at);
            changed = true;
        }
        changed
    }

    pub(super) fn begin_transfer(
        &mut self,
        id: &str,
        sha256: String,
        bytes: usize,
        repository_id: String,
    ) -> io::Result<()> {
        let dispatch = Dispatch {
            sha256,
            bytes,
            repository_id: Some(repository_id),
            request_tagged: true,
        };
        let job = self
            .jobs
            .iter_mut()
            .find(|job| job.id == id)
            .ok_or_else(invalid)?;
        if job.phase != Phase::Accepted
            || job.destination.is_none()
            || !dispatch.valid()
            || (job.expected_repository_id.is_some()
                && job.expected_repository_id != dispatch.repository_id)
        {
            return Err(invalid());
        }
        job.dispatch = Some(dispatch);
        job.phase = Phase::Transferring;
        job.updated_at = now().max(job.updated_at);
        Ok(())
    }

    pub(super) fn close(&mut self, id: &str, reason: CloseReason) -> io::Result<()> {
        let job = self
            .jobs
            .iter_mut()
            .find(|job| job.id == id)
            .ok_or_else(invalid)?;
        if job.phase == Phase::ClosedUnverified
            && job
                .closure
                .as_ref()
                .is_some_and(|closure| closure.reason == reason)
        {
            return Ok(());
        }
        if job.phase != Phase::Uncertain {
            return Err(invalid());
        }
        job.phase = Phase::ClosedUnverified;
        job.updated_at = now().max(job.updated_at);
        job.closure = Some(Closure {
            reason,
            closed_at: job.updated_at,
            closed_by: "registeredAdministrator".to_owned(),
        });
        Ok(())
    }

    pub(super) fn transition(
        &mut self,
        id: &str,
        expected: Phase,
        next: Phase,
        receipt: Option<Receipt>,
    ) -> io::Result<()> {
        let job = self
            .jobs
            .iter_mut()
            .find(|job| job.id == id)
            .ok_or_else(invalid)?;
        if job.phase != expected
            || !matches!(
                (expected, next),
                (Phase::Accepted, Phase::Failed)
                    | (Phase::Transferring, Phase::Verified | Phase::Uncertain)
                    | (Phase::Uncertain, Phase::Verified)
            )
            || (next == Phase::Verified) != receipt.is_some()
        {
            return Err(invalid());
        }
        let evidence = receipt.map(|receipt| Evidence {
            snapshot_id: receipt.snapshot_id().to_owned(),
            sha256: receipt.sha256().to_owned(),
            bytes: receipt.bytes(),
            repository_id: Some(receipt.repository_id().to_owned()),
        });
        if let Some(evidence) = &evidence {
            if !job
                .dispatch
                .as_ref()
                .is_some_and(|dispatch| dispatch.matches(evidence))
            {
                return Err(invalid());
            }
        }
        job.phase = next;
        job.updated_at = now().max(job.updated_at);
        job.receipt = evidence;
        Ok(())
    }
}
