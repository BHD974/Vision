//! Captures provider settings once for a bounded personal history scan.
use super::*;
use crate::gateway::personal_identity::PersonalIdentity;
use crate::models::RadarrSettings;
use std::sync::atomic::Ordering;

pub(super) struct IdentitySnapshot {
    pub(super) identity: PersonalIdentity,
    pub(super) revision: u64,
}

impl IdentitySnapshot {
    pub(super) async fn capture(c: &Shared) -> Option<Self> {
        let _guard = c.gateway.history_lock.lock().await;
        let identity = crate::gateway::personal_identity::load(c).await.ok()?;
        Some(Self {
            identity,
            revision: c.gateway.history_revision.load(Ordering::SeqCst),
        })
    }

    pub(super) fn current(&self, c: &Shared) -> bool {
        c.gateway.history_revision.load(Ordering::SeqCst) == self.revision
    }
}

pub(super) struct Snapshot {
    source: Source,
    settings: RadarrSettings,
    pub(super) connection: String,
}

impl Snapshot {
    pub(super) async fn capture(c: &Shared, source: Source) -> Option<Self> {
        let settings = match source {
            Source::Plex => c.plex.read().await.clone(),
            Source::Jellyfin => c.jellyfin.read().await.clone(),
            Source::Quven => return None,
        }?;
        let connection = index::fingerprint(&settings)?;
        Some(Self {
            source,
            settings,
            connection,
        })
    }

    pub(super) async fn current(&self, c: &Shared) -> bool {
        index::connection(c, self.source).await.as_deref() == Some(self.connection.as_str())
    }

    pub(super) async fn page(
        &self,
        c: &Shared,
        identity: &PersonalIdentity,
        offset: u64,
    ) -> Option<Value> {
        match self.source {
            Source::Plex => crate::plex::personal_history_page(c, &self.settings, offset)
                .await
                .ok(),
            Source::Jellyfin => crate::jellyfin::personal_playback(
                c,
                &self.settings,
                identity.jellyfin_user()?,
                offset,
            )
            .await
            .ok(),
            Source::Quven => None,
        }
    }
}

pub(super) fn unavailable(reason: &str) -> Value {
    json!({"availability":"unavailable","reason":reason,"items":[],"serverWide":false,
        "personalHistoryEstablished":false,"completeHistoryEstablished":false,
        "absenceProvesUnwatched":false})
}
