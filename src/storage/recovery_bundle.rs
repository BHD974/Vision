//! Closed, bounded assembly of the previously verified capture primitives.
pub use super::recovery::Source;
use super::{
    recovery::valid_selection,
    recovery_capture::CapturedFile,
    recovery_member::Member,
    recovery_personal::{capture_personal, PersonalSelection},
    recovery_playback::capture_playback,
    recovery_settings::{capture_settings, SettingsCapture},
    recovery_sqlite::SqliteCapture,
};
use crate::models::Config;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

#[path = "recovery_package.rs"]
mod package;
pub use package::{PreparedPackage, VerifiedReadback};

#[path = "recovery_restore.rs"]
mod restore;
pub use restore::{
    admit_isolated_restore, validate_restore_package, ExtractionEvidence, RestoreAdmission,
    ValidatedPackage,
};

const CAPTURE_DEADLINE: Duration = Duration::from_secs(30);
const MAX_RAW_BYTES: usize = 130 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum State {
    Captured,
    Unconfigured,
    AbsentDocument,
}

enum Payload {
    File(CapturedFile),
    Database(SqliteCapture),
}

impl Payload {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::File(file) => file.bytes(),
            Self::Database(db) => db.bytes(),
        }
    }

    fn digest(&self) -> [u8; 32] {
        match self {
            Self::File(file) => file.digest(),
            Self::Database(db) => db.digest(),
        }
    }
}

struct Entry {
    state: State,
    captured_at: u64,
    payload: Option<Payload>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct MemberRecord {
    member: Member,
    schema: u8,
    state: State,
    captured_at: u64,
    #[serde(deserialize_with = "restore::required_option")]
    bytes: Option<usize>,
    #[serde(deserialize_with = "restore::required_option")]
    sha256: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Manifest {
    schema: u8,
    started_at: u64,
    finished_at: u64,
    #[serde(deserialize_with = "restore::bounded_vec::<_, _, 6>")]
    sources: Vec<Source>,
    #[serde(deserialize_with = "restore::bounded_vec::<_, _, 18>")]
    members: Vec<MemberRecord>,
    selection_complete: bool,
    cross_source_atomic: bool,
    provider_history_complete: bool,
    requires_original_deployment_key: bool,
    requires_independent_repository_key: bool,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn check(cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

fn now() -> u64 {
    crate::security::session::now()
}

fn entry(state: State, captured_at: u64, payload: Option<Payload>) -> Entry {
    Entry {
        state,
        captured_at,
        payload,
    }
}

fn settings_member(member: Member) -> bool {
    matches!(
        member,
        Member::Radarr
            | Member::Sonarr
            | Member::Lidarr
            | Member::Prowlarr
            | Member::Plex
            | Member::Quven
            | Member::QuvenMcp
            | Member::Jellyfin
            | Member::Tdarr
            | Member::Dsm
            | Member::Truenas
            | Member::Unraid
    )
}

async fn collect(
    c: &Arc<Config>,
    sources: &[Source],
    cancelled: &Arc<AtomicBool>,
) -> io::Result<BTreeMap<Member, Entry>> {
    let mut entries = BTreeMap::new();
    let members: BTreeSet<_> = sources
        .iter()
        .flat_map(|source| source.members().iter().copied())
        .collect();
    for member in members
        .into_iter()
        .filter(|member| settings_member(*member))
    {
        check(cancelled)?;
        let capture = match capture_settings(c, member).await? {
            SettingsCapture::Captured(file) => {
                entry(State::Captured, now(), Some(Payload::File(file)))
            }
            SettingsCapture::Unconfigured => entry(State::Unconfigured, now(), None),
        };
        entries.insert(member, capture);
    }
    let selection = match (
        sources.contains(&Source::PersonalMemory),
        sources.contains(&Source::PersonalHistory),
    ) {
        (true, true) => Some(PersonalSelection::Both),
        (true, false) => Some(PersonalSelection::Memory),
        (false, true) => Some(PersonalSelection::History),
        (false, false) => None,
    };
    if let Some(selection) = selection {
        check(cancelled)?;
        let capture = capture_personal(c, selection).await?;
        for (member, file) in capture.members {
            let item = match file {
                Some(file) => entry(
                    State::Captured,
                    capture.captured_at,
                    Some(Payload::File(file)),
                ),
                None => entry(State::AbsentDocument, capture.captured_at, None),
            };
            entries.insert(member, item);
        }
    }
    if sources.contains(&Source::GlobalPlayback) {
        check(cancelled)?;
        let database = capture_playback(c, cancelled.clone()).await?;
        entries.insert(
            Member::VerifiedPlaybackDatabase,
            entry(State::Captured, now(), Some(Payload::Database(database))),
        );
    }
    Ok(entries)
}

fn manifest(
    sources: &[Source],
    started_at: u64,
    entries: &BTreeMap<Member, Entry>,
) -> io::Result<Manifest> {
    let expected: BTreeSet<_> = sources
        .iter()
        .flat_map(|source| source.members().iter().copied())
        .collect();
    if !entries.keys().copied().eq(expected) {
        return Err(invalid("Recovery selection is incomplete"));
    }
    let mut total = 0_usize;
    let mut members = Vec::new();
    for (&member, item) in entries {
        let (bytes, sha256) = match &item.payload {
            Some(data) => {
                total = total
                    .checked_add(data.bytes().len())
                    .filter(|sum| *sum <= MAX_RAW_BYTES)
                    .ok_or_else(|| invalid("Recovery bundle exceeds size limit"))?;
                (
                    Some(data.bytes().len()),
                    Some(crate::security::crypto::lower_hex(&data.digest())),
                )
            }
            None => (None, None),
        };
        members.push(MemberRecord {
            member,
            schema: 1,
            state: item.state,
            captured_at: item.captured_at,
            bytes,
            sha256,
        });
    }
    if total == 0 {
        return Err(invalid("Recovery selection contains no data"));
    }
    Ok(Manifest {
        schema: 1,
        started_at,
        finished_at: now(),
        sources: sources.to_vec(),
        members,
        selection_complete: true,
        cross_source_atomic: false,
        provider_history_complete: false,
        requires_original_deployment_key: entries
            .iter()
            .any(|(member, entry)| settings_member(*member) && entry.payload.is_some()),
        requires_independent_repository_key: true,
    })
}

struct CancelOnDrop(Option<Arc<AtomicBool>>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(flag) = &self.0 {
            flag.store(true, Ordering::Release);
        }
    }
}

/// Captures a closed selection and prepares it for an independent encrypted repository.
///
/// # Errors
/// Rejects invalid selection, missing required data, cancellation, timeout,
/// stale playback/personal generation, or size violations. Explicit absences
/// are not silently omitted. Captures are source-consistent, not globally atomic.
/// The supplied cancellation flag is dedicated to this capture attempt.
pub async fn prepare_bundle(
    c: &Arc<Config>,
    sources: &[Source],
    cancelled: Arc<AtomicBool>,
) -> io::Result<PreparedPackage> {
    if !valid_selection(sources) {
        return Err(invalid("Invalid recovery selection"));
    }
    let mut cancel_on_drop = CancelOnDrop(Some(cancelled.clone()));
    let started_at = now();
    let playback = c.gateway.playback_revision.load(Ordering::SeqCst);
    let history = c.gateway.history_revision.load(Ordering::SeqCst);
    let capture = async {
        let entries = collect(c, sources, &cancelled).await?;
        check(&cancelled)?;
        if c.gateway.playback_revision.load(Ordering::SeqCst) != playback
            || c.gateway.history_revision.load(Ordering::SeqCst) != history
        {
            return Err(invalid("Recovery source binding changed"));
        }
        let manifest = manifest(sources, started_at, &entries)?;
        let flag = cancelled.clone();
        let package =
            tokio::task::spawn_blocking(move || package::encode(manifest, entries, &flag));
        package
            .await
            .map_err(|_| invalid("Recovery package interrupted"))?
    };
    let result = tokio::time::timeout(CAPTURE_DEADLINE, capture)
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?;
    if result.is_ok() {
        cancel_on_drop.0 = None;
    }
    result
}

#[cfg(test)]
#[path = "recovery_bundle_tests.rs"]
mod tests;
