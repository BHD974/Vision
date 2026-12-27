//! Validates only captured personal index bytes against their current owner.
use super::*;
use crate::storage::{recovery_capture::exact_document, recovery_member::Member};
use std::io;

/// Rejects stale identities, stale connections, and invalid index shapes.
pub(crate) async fn validate_history_capture(
    c: &Shared,
    member: Member,
    bytes: &[u8],
    identity: &PersonalIdentity,
) -> io::Result<()> {
    let source = match member {
        Member::PersonalPlexIndex => Source::Plex,
        Member::PersonalQuvenIndex => Source::Quven,
        Member::PersonalJellyfinIndex => Source::Jellyfin,
        _ => return Err(invalid()),
    };
    let current = connection(c, source).await.ok_or_else(invalid)?;
    validate_archived_history(member, bytes, identity, Some(&current))?;
    Ok(())
}

/// Validates an archived index without reading active configuration.
/// False means the connection cannot be verified from the archive alone.
pub(crate) fn validate_archived_history(
    member: Member,
    bytes: &[u8],
    identity: &PersonalIdentity,
    expected: Option<&str>,
) -> io::Result<bool> {
    let source = match member {
        Member::PersonalPlexIndex => Source::Plex,
        Member::PersonalQuvenIndex => Source::Quven,
        Member::PersonalJellyfinIndex => Source::Jellyfin,
        _ => return Err(invalid()),
    };
    let stored: Index = exact_document(bytes)?;
    if (!matches!(source, Source::Quven) && !configured(identity, source))
        || &stored.identity != identity
        || stored.connection.len() != 64
        || !stored
            .connection
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || expected.is_some_and(|connection| stored.connection != connection)
        || stored.events.len() > MAX_EVENTS
        || stored.next_page > MAX_PAGE
        || stored
            .source_page_limit_reached
            .is_some_and(|limited| !limited || stored.next_page != MAX_PAGE)
        || stored.updated_at == 0
    {
        return Err(invalid());
    }
    Ok(expected.is_some())
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid or stale personal index",
    )
}
