//! Strict in-memory validation before any isolated recovery materialization.
use super::{
    check, invalid, package::MAX_PACKAGE_BYTES, settings_member, valid_selection, Manifest, Member,
    Source, State, MAX_RAW_BYTES,
};
use crate::storage::{
    recovery_capture::MAX_FILE_BYTES, recovery_personal::MAX_GROUP_BYTES,
    recovery_settings::MAX_SETTINGS_BYTES, recovery_sqlite::MAX_SNAPSHOT_BYTES,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{
    de::{SeqAccess, Visitor},
    Deserialize, Deserializer,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, io,
    marker::PhantomData,
    sync::atomic::AtomicBool,
};

#[path = "recovery_restore_owners.rs"]
mod owners;

#[path = "recovery_restore_extract.rs"]
mod extract;
pub use extract::ExtractionEvidence;

#[path = "recovery_restore_admission.rs"]
mod admission;
pub use admission::{admit_isolated_restore, RestoreAdmission};

// Option-valued fields must be explicitly present, even when null.
pub(super) fn required_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

pub(super) fn bounded_vec<'de, D, T, const N: usize>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Bounded<T, const N: usize>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>, const N: usize> Visitor<'de> for Bounded<T, N> {
        type Value = Vec<T>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("bounded recovery sequence")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Vec<T>, A::Error> {
            let mut values = Vec::with_capacity(N);
            while let Some(value) = sequence.next_element()? {
                if values.len() == N {
                    return Err(serde::de::Error::custom("Recovery sequence too long"));
                }
                values.push(value);
            }
            Ok(values)
        }
    }

    deserializer.deserialize_seq(Bounded::<T, N>(PhantomData))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload<'a> {
    member: Member,
    base64: &'a str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Package<'a> {
    manifest: Manifest,
    #[serde(borrow, deserialize_with = "bounded_vec::<_, _, 18>")]
    payloads: Vec<Payload<'a>>,
}

/// Structurally verified, sensitive package in memory; not application-level
/// restoration proof. No filesystem paths or executable operations are exposed.
pub struct ValidatedPackage {
    manifest: Manifest,
    payloads: BTreeMap<Member, Vec<u8>>,
}

impl ValidatedPackage {
    /// Authenticates captured settings with the original deployment key and
    /// validates personal identity and memory against the archived identity.
    /// No active configuration, filesystem or provider is consulted.
    /// History indexes, metadata and SQLite remain separate validation gates.
    ///
    /// # Errors
    /// Rejects missing or incorrect keys, incompatible settings, invalid identity,
    /// stale memory or cancellation.
    pub fn validate_settings_and_memory(
        &self,
        deployment_key: Option<&str>,
        cancelled: &AtomicBool,
    ) -> io::Result<()> {
        owners::validate(self, deployment_key, cancelled)
    }

    /// Validates archived personal history and metadata without live providers.
    /// Returns members whose connection could not be verified because the
    /// corresponding settings were not selected. An empty result means all
    /// present history members passed their archived connection checks.
    ///
    /// # Errors
    /// Rejects invalid owner data, mismatched connections, explicitly absent
    /// required settings, incorrect keys or cancellation.
    pub fn validate_history(
        &self,
        deployment_key: Option<&str>,
        cancelled: &AtomicBool,
    ) -> io::Result<Vec<Member>> {
        owners::validate_history(self, deployment_key, cancelled)
    }

    /// Checks the archived Global Playback database in isolated read-only memory.
    /// No active database, provider or migration is consulted. False means
    /// Global Playback was not included in this archive.
    ///
    /// # Errors
    /// Rejects invalid, corrupt or incompatible images and interrupted checks.
    pub fn validate_playback(&self, cancelled: std::sync::Arc<AtomicBool>) -> io::Result<bool> {
        check(&cancelled)?;
        let Some(bytes) = self.payload(Member::VerifiedPlaybackDatabase) else {
            return Ok(false);
        };
        crate::storage::recovery_sqlite::validate_snapshot(
            bytes,
            cancelled,
            crate::plex::global::recovery::validate_database,
        )?;
        Ok(true)
    }

    /// Performs an isolated extraction and independent readback of captured members.
    /// No path, active configuration, persistent file or credential export.
    ///
    /// # Errors
    /// Rejects failed owner checks, invalid SQLite, cancellation, allocation,
    /// sealing, write or readback errors.
    pub fn extract_isolated(
        &self,
        deployment_key: Option<&str>,
        cancelled: std::sync::Arc<AtomicBool>,
    ) -> io::Result<ExtractionEvidence> {
        extract::run(self, deployment_key, cancelled, admission::deadline())
    }

    /// Returns exactly the selected source groups.
    pub fn sources(&self) -> &[Source] {
        &self.manifest.sources
    }

    /// Reports whether a member was selected, including explicit absences.
    pub fn member_selected(&self, member: Member) -> bool {
        self.manifest
            .members
            .iter()
            .any(|item| item.member == member)
    }

    /// Returns verified member bytes; None means absent or not selected.
    pub fn payload(&self, member: Member) -> Option<&[u8]> {
        self.payloads.get(&member).map(Vec::as_slice)
    }

    /// Reports whether captured ciphertext needs the original deployment key.
    pub fn requires_original_deployment_key(&self) -> bool {
        self.manifest.requires_original_deployment_key
    }
}

fn member_limit(member: Member) -> usize {
    if settings_member(member) {
        MAX_SETTINGS_BYTES as usize
    } else if member == Member::VerifiedPlaybackDatabase {
        MAX_SNAPSHOT_BYTES as usize
    } else {
        MAX_FILE_BYTES as usize
    }
}

fn manifest_valid(manifest: &Manifest) -> bool {
    if manifest.schema != 1
        || !valid_selection(&manifest.sources)
        || !manifest.selection_complete
        || manifest.cross_source_atomic
        || manifest.provider_history_complete
        || !manifest.requires_independent_repository_key
        || manifest.finished_at < manifest.started_at
    {
        return false;
    }
    let expected: BTreeSet<_> = manifest
        .sources
        .iter()
        .flat_map(|source| source.members().iter().copied())
        .collect();
    let actual: BTreeSet<_> = manifest
        .members
        .iter()
        .map(|record| record.member)
        .collect();
    actual == expected
        && actual.len() == manifest.members.len()
        && manifest.requires_original_deployment_key
            == manifest
                .members
                .iter()
                .any(|record| settings_member(record.member) && record.state == State::Captured)
}

fn absent_valid(member: Member, state: State) -> bool {
    match state {
        State::Captured => false,
        State::Unconfigured => settings_member(member),
        State::AbsentDocument => {
            !settings_member(member) && member != Member::VerifiedPlaybackDatabase
        }
    }
}

/// Validates an authenticated readback against an independently obtained digest.
/// This checks the closed envelope and member bytes, not owner schemas, keys or
/// application semantics. It never writes files, reads providers or starts jobs.
///
/// # Errors
/// Rejects unsupported versions, missing/duplicate/unknown fields or members,
/// inconsistent absences, invalid Base64, size/digest mismatch and cancellation.
/// The caller must enforce a separate readback deadline and memory admission.
pub fn validate_restore_package(
    bytes: &[u8],
    expected_digest: &[u8; 32],
    cancelled: &AtomicBool,
) -> io::Result<ValidatedPackage> {
    check(cancelled)?;
    if bytes.is_empty() || bytes.len() > MAX_PACKAGE_BYTES {
        return Err(invalid("Invalid recovery package size"));
    }
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    if &digest != expected_digest {
        return Err(invalid("Recovery package digest mismatch"));
    }
    check(cancelled)?;
    let package: Package<'_> =
        serde_json::from_slice(bytes).map_err(|_| invalid("Invalid recovery package envelope"))?;
    if !manifest_valid(&package.manifest) {
        return Err(invalid("Invalid recovery manifest"));
    }
    let mut encoded = BTreeMap::new();
    for payload in package.payloads {
        if encoded.insert(payload.member, payload.base64).is_some() {
            return Err(invalid("Duplicate recovery payload"));
        }
    }
    let mut total = 0_usize;
    let mut personal = 0_usize;
    let mut payloads = BTreeMap::new();
    for record in &package.manifest.members {
        check(cancelled)?;
        if record.schema != 1
            || !(package.manifest.started_at..=package.manifest.finished_at)
                .contains(&record.captured_at)
        {
            return Err(invalid("Invalid recovery member metadata"));
        }
        let payload = encoded.remove(&record.member);
        if record.state != State::Captured {
            if !absent_valid(record.member, record.state)
                || record.bytes.is_some()
                || record.sha256.is_some()
                || payload.is_some()
            {
                return Err(invalid("Invalid absent recovery member"));
            }
            continue;
        }
        let length = record
            .bytes
            .filter(|length| (1..=member_limit(record.member)).contains(length))
            .ok_or_else(|| invalid("Invalid recovery member size"))?;
        total = total
            .checked_add(length)
            .filter(|sum| *sum <= MAX_RAW_BYTES)
            .ok_or_else(|| invalid("Recovery package exceeds raw size limit"))?;
        if !settings_member(record.member) && record.member != Member::VerifiedPlaybackDatabase {
            personal = personal
                .checked_add(length)
                .filter(|sum| *sum <= MAX_GROUP_BYTES as usize)
                .ok_or_else(|| invalid("Recovery personal group exceeds size limit"))?;
        }
        let encoded = payload.ok_or_else(|| invalid("Missing recovery payload"))?;
        if encoded.len() != length.div_ceil(3) * 4 {
            return Err(invalid("Invalid recovery payload encoded length"));
        }
        let decoded = STANDARD
            .decode(encoded)
            .map_err(|_| invalid("Invalid recovery payload encoding"))?;
        let digest: [u8; 32] = Sha256::digest(&decoded).into();
        let digest = crate::security::crypto::lower_hex(&digest);
        if decoded.len() != length || record.sha256.as_deref() != Some(digest.as_str()) {
            return Err(invalid("Recovery member digest or size mismatch"));
        }
        payloads.insert(record.member, decoded);
    }
    check(cancelled)?;
    if !encoded.is_empty() || payloads.is_empty() {
        return Err(invalid("Unexpected or empty recovery payload selection"));
    }
    Ok(ValidatedPackage {
        manifest: package.manifest,
        payloads,
    })
}
