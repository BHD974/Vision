//! Offline checks against archived owner data, never against active configuration.
use super::{check, invalid, settings_member, Member, ValidatedPackage};
use crate::{
    gateway::{memory::validate_recovery_memory, personal_identity::PersonalIdentity},
    models::RadarrSettings,
    quven::mcp::McpSettings,
    storage::{
        recovery_capture::exact_document,
        recovery_settings::{authenticate, validate_nas, QUVEN_MCP_PURPOSE, SETTINGS_PURPOSE},
    },
};
use std::{io, sync::atomic::AtomicBool};

pub(super) fn validate(
    package: &ValidatedPackage,
    deployment_key: Option<&str>,
    cancelled: &AtomicBool,
) -> io::Result<()> {
    check(cancelled)?;
    for (&member, bytes) in &package.payloads {
        check(cancelled)?;
        if !settings_member(member) {
            continue;
        }
        let key = deployment_key
            .filter(|key| !key.is_empty())
            .ok_or_else(|| invalid("Original recovery deployment key required"))?;
        if matches!(member, Member::Dsm | Member::Unraid | Member::Truenas) {
            validate_nas(member, bytes, key)?;
        } else if member == Member::QuvenMcp {
            authenticate::<McpSettings>(bytes, key, QUVEN_MCP_PURPOSE)?;
        } else {
            authenticate::<RadarrSettings>(bytes, key, SETTINGS_PURPOSE)?;
        }
    }
    let identity: PersonalIdentity = match package.payload(Member::PersonalIdentity) {
        Some(bytes) => exact_document(bytes)?,
        None => PersonalIdentity::default(),
    };
    if !identity.valid() {
        return Err(invalid("Invalid recovery personal identity"));
    }
    check(cancelled)?;
    if let Some(bytes) = package.payload(Member::PersonalMemory) {
        validate_recovery_memory(bytes, &identity)?;
    }
    check(cancelled)
}

/// Verifies each selected history member and returns those lacking archived
/// connection evidence. An absent connection is not a successful binding.
pub(super) fn validate_history(
    package: &ValidatedPackage,
    deployment_key: Option<&str>,
    cancelled: &AtomicBool,
) -> io::Result<Vec<Member>> {
    validate(package, deployment_key, cancelled)?;
    let identity: PersonalIdentity = match package.payload(Member::PersonalIdentity) {
        Some(bytes) => exact_document(bytes)?,
        None => PersonalIdentity::default(),
    };
    let connection = |member| -> io::Result<Option<String>> {
        let Some(bytes) = package.payload(member) else {
            if package.member_selected(member) {
                return Err(invalid("Archived history connection explicitly absent"));
            }
            return Ok(None);
        };
        let key = deployment_key.ok_or_else(|| invalid("Original deployment key required"))?;
        let fingerprint = if member == Member::QuvenMcp {
            let settings = authenticate::<McpSettings>(bytes, key, QUVEN_MCP_PURPOSE)?;
            if !settings.enabled {
                return Err(invalid("Archived Quven MCP disabled"));
            }
            crate::quven::mcp::fingerprint(&settings)
        } else {
            let settings = authenticate::<RadarrSettings>(bytes, key, SETTINGS_PURPOSE)?;
            crate::gateway::history_fingerprint(&settings)
        };
        fingerprint
            .map(Some)
            .ok_or_else(|| invalid("Archived connection fingerprint unavailable"))
    };
    let mut unverified = Vec::new();
    for (member, owner) in [
        (Member::PersonalPlexIndex, Member::Plex),
        (Member::PersonalQuvenIndex, Member::QuvenMcp),
        (Member::PersonalJellyfinIndex, Member::Jellyfin),
        (Member::PersonalPlexMetadata, Member::Plex),
    ] {
        check(cancelled)?;
        let Some(bytes) = package.payload(member) else {
            continue;
        };
        let expected = connection(owner)?;
        let bound = if member == Member::PersonalPlexMetadata {
            crate::plex::validate_archived_metadata(bytes, expected.as_deref())?
        } else {
            crate::gateway::validate_archived_history(
                member,
                bytes,
                &identity,
                expected.as_deref(),
            )?
        };
        if !bound {
            unverified.push(member);
        }
    }
    check(cancelled)?;
    Ok(unverified)
}
