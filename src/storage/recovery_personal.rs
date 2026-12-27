//! Captures personal documents under their shared persistence lock.
use super::{
    recovery::Source,
    recovery_capture::{capture_group, exact_document, CapturedFile},
    recovery_member::Member,
};
use crate::{gateway::personal_identity::PersonalIdentity, models::Config};
use std::{collections::BTreeSet, io, sync::atomic::Ordering, sync::Arc};

pub(super) const MAX_GROUP_BYTES: u64 = 64 * 1024 * 1024;

/// Selects only the two closed personal source groups.
pub enum PersonalSelection {
    /// Identity and explicit preferences.
    Memory,
    /// Identity, personal indexes and Plex metadata.
    History,
    /// Both groups, with the shared identity captured once.
    Both,
}

/// In-memory snapshot of the selected persisted personal documents.
pub struct PersonalCapture {
    /// Each selected member is represented; None means absent, not complete history.
    pub members: Vec<(Member, Option<CapturedFile>)>,
    /// Local identity generation observed under the shared lock.
    pub revision: u64,
    /// Local capture completion time in Unix seconds.
    pub captured_at: u64,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Captures and validates personal documents without network access or staging.
///
/// # Errors
/// Rejects invalid files, stale bindings, unsafe paths and inconsistent revisions.
/// Absence is explicit; it does not prove that provider history is complete.
pub async fn capture_personal(
    c: &Arc<Config>,
    selection: PersonalSelection,
) -> io::Result<PersonalCapture> {
    let sources: &[Source] = match selection {
        PersonalSelection::Memory => &[Source::PersonalMemory],
        PersonalSelection::History => &[Source::PersonalHistory],
        PersonalSelection::Both => &[Source::PersonalMemory, Source::PersonalHistory],
    };
    let members: BTreeSet<_> = sources
        .iter()
        .flat_map(|s| s.members().iter().copied())
        .collect();
    let members: Vec<_> = members.into_iter().collect();
    let _guard = c.gateway.history_lock.lock().await;
    let revision = c.gateway.history_revision.load(Ordering::SeqCst);
    let root = c.gateway.personal_recovery_root().to_owned();
    let task = tokio::task::spawn_blocking(move || capture_group(&root, &members, MAX_GROUP_BYTES));
    let members = task
        .await
        .map_err(|_| invalid("Personal capture interrupted"))??;
    let identity_file = members
        .iter()
        .find(|(member, _)| *member == Member::PersonalIdentity)
        .ok_or_else(|| invalid("Recovery identity selection missing"))?;
    let identity: PersonalIdentity = match &identity_file.1 {
        Some(file) => exact_document(file.bytes())?,
        None => PersonalIdentity::default(),
    };
    if !identity.valid() {
        return Err(invalid("Invalid personal identity"));
    }
    for (member, file) in &members {
        let Some(file) = file else {
            continue;
        };
        match member {
            Member::PersonalIdentity => {}
            Member::PersonalMemory => {
                crate::gateway::memory::validate_recovery_memory(file.bytes(), &identity)?;
            }
            Member::PersonalPlexIndex
            | Member::PersonalQuvenIndex
            | Member::PersonalJellyfinIndex => {
                crate::gateway::validate_history_capture(c, *member, file.bytes(), &identity)
                    .await?;
            }
            Member::PersonalPlexMetadata => {
                crate::plex::validate_recovery_metadata(c, file.bytes()).await?;
            }
            _ => return Err(invalid("Unexpected personal member")),
        }
    }
    if c.gateway.history_revision.load(Ordering::SeqCst) != revision {
        return Err(invalid("Personal identity changed during capture"));
    }
    Ok(PersonalCapture {
        members,
        revision,
        captured_at: crate::security::session::now(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes_gcm::aead::{rand_core::RngCore, OsRng};
    use serde_json::json;
    use std::{fs, path::PathBuf};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let mut random = [0u8; 16];
            OsRng.fill_bytes(&mut random);
            let dir = std::env::temp_dir().join(format!(
                "vision-recovery-personal-{:032x}",
                u128::from_le_bytes(random)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn identity(id: u64) -> serde_json::Value {
        json!({"plexAccountId":id,"quvenViewerId":null,"jellyfinUserId":null})
    }

    #[tokio::test]
    async fn deduplicates_identity_and_preserves_explicit_absence() {
        let fixture = Fixture::new();
        let c = crate::router_tests::test_state(&fixture.0);
        let data = serde_json::to_vec(&identity(42)).unwrap();
        let path = fixture.0.join("personal-identity.json");
        fs::write(&path, &data).unwrap();
        let capture = capture_personal(&c, PersonalSelection::Both).await.unwrap();
        assert_eq!(capture.members.len(), 6);
        let present = capture.members.iter().filter(|(_, file)| file.is_some());
        assert_eq!(present.count(), 1);
        assert!(capture.members[0].0 == Member::PersonalIdentity);
        assert_eq!(capture.members[0].1.as_ref().unwrap().bytes(), data);
        assert_eq!(fs::read(path).unwrap(), data);
    }

    #[tokio::test]
    async fn rejects_stale_identity_and_corrupt_memory() {
        let fixture = Fixture::new();
        let c = crate::router_tests::test_state(&fixture.0);
        fs::write(
            fixture.0.join("personal-identity.json"),
            serde_json::to_vec(&identity(42)).unwrap(),
        )
        .unwrap();
        let memory = fixture.0.join("personal-memory.json");
        let mut document = json!({
            "version":1,"revision":1,"statement":{"identity":identity(43),
            "updated_at":1,"entry":{"audioLanguage":"fr","seasonPolicy":null,
            "preferredGenres":[],"avoidedGenres":[]}}
        });
        fs::write(&memory, serde_json::to_vec(&document).unwrap()).unwrap();
        assert!(capture_personal(&c, PersonalSelection::Memory)
            .await
            .is_err());
        document["statement"]["identity"] = identity(42);
        fs::write(&memory, serde_json::to_vec(&document).unwrap()).unwrap();
        assert!(capture_personal(&c, PersonalSelection::Memory)
            .await
            .is_ok());
        document["version"] = json!(99);
        fs::write(&memory, serde_json::to_vec(&document).unwrap()).unwrap();
        assert!(capture_personal(&c, PersonalSelection::Memory)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn respects_history_lock_and_rejects_stale_connection() {
        let fixture = Fixture::new();
        let c = crate::router_tests::test_state(&fixture.0);
        let settings = crate::models::RadarrSettings {
            url: "https://example.invalid".into(),
            api_key: "fixture".into(),
        };
        let bytes = serde_json::to_vec(&(&settings.url, &settings.api_key)).unwrap();
        use sha2::{Digest, Sha256};
        let connection = crate::security::crypto::lower_hex(&Sha256::digest(bytes));
        *c.plex.write().await = Some(settings);
        fs::write(
            fixture.0.join("personal-identity.json"),
            serde_json::to_vec(&identity(42)).unwrap(),
        )
        .unwrap();
        let path = fixture.0.join("personal-plex-index.json");
        let mut doc = json!({"identity":identity(42),"connection":connection,"events":[],
            "updated_at":1,"truncated":false,"next_page":0});
        fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
        let lock = c.gateway.history_lock.lock().await;
        let mut future = Box::pin(capture_personal(&c, PersonalSelection::History));
        let blocked = tokio::time::timeout(std::time::Duration::from_millis(5), &mut future);
        assert!(blocked.await.is_err());
        drop(lock);
        assert!(future.await.is_ok());
        doc["connection"] = json!("stale");
        fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
        assert!(capture_personal(&c, PersonalSelection::History)
            .await
            .is_err());
    }
}
