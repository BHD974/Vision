//! Capture original encrypted settings only. No HTTP or job entry point.
use super::{
    recovery_capture::{capture_owned, filename, CapturedFile},
    recovery_member::Member,
};
use crate::{
    downloads::{download_station, truenas, unraid},
    models::Config,
    security::crypto::{decrypt_typed, matches_current_ciphertext},
};
use serde::{de::DeserializeOwned, Serialize};
use std::{io, path::Path};
use tokio::sync::RwLock;

pub(super) const MAX_SETTINGS_BYTES: u64 = 128 * 1024;
pub(super) const SETTINGS_PURPOSE: &[u8] = b"settings";
pub(super) const QUVEN_MCP_PURPOSE: &[u8] = b"quven-mcp-settings";

/// Explicit result for one configured or unconfigured integration.
pub enum SettingsCapture {
    /// Verified original encrypted bytes, never decrypted for the archive.
    Captured(CapturedFile),
    /// The owner has no loaded configuration and its file is absent.
    Unconfigured,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Authenticates a persisted document against its exact owner schema and purpose.
pub(super) fn authenticate<T: DeserializeOwned + Serialize>(
    bytes: &[u8],
    key: &str,
    purpose: &[u8],
) -> io::Result<T> {
    let value: T = decrypt_typed(bytes, key, purpose)
        .ok_or_else(|| invalid("Recovery settings authentication failed"))?;
    if !matches_current_ciphertext(bytes, &value, key, purpose) {
        return Err(invalid("Recovery settings schema mismatch"));
    }
    Ok(value)
}

/// Checks a NAS member offline without invoking a provider.
pub(super) fn validate_nas(member: Member, bytes: &[u8], key: &str) -> io::Result<()> {
    if member == Member::Dsm {
        let purpose = download_station::DSM_SETTINGS.purpose;
        authenticate::<download_station::DsmConnection>(bytes, key, purpose)?;
    } else if member == Member::Truenas {
        authenticate::<truenas::Connection>(bytes, key, truenas::SETTINGS.purpose)?;
    } else if member == Member::Unraid {
        authenticate::<unraid::Connection>(bytes, key, unraid::SETTINGS.purpose)?;
    } else {
        return Err(invalid("Not a NAS settings member"));
    }
    Ok(())
}

async fn capture<T: Serialize>(
    path: &Path,
    member: Member,
    state: &RwLock<Option<T>>,
    token: &str,
    purpose: &[u8],
) -> io::Result<SettingsCapture> {
    let guard = state.read().await;
    let path = path.to_owned();
    let task =
        tokio::task::spawn_blocking(move || capture_owned(&path, member, MAX_SETTINGS_BYTES));
    let file = task
        .await
        .map_err(|_| invalid("Recovery settings capture interrupted"))??;
    match (guard.as_ref(), file) {
        (None, None) => Ok(SettingsCapture::Unconfigured),
        (Some(settings), Some(file))
            if matches_current_ciphertext(file.bytes(), settings, token, purpose) =>
        {
            Ok(SettingsCapture::Captured(file))
        }
        _ => Err(invalid("Recovery settings missing, invalid or changed")),
    }
}

/// Captures exactly one encrypted settings member under its persistence owner.
///
/// # Errors
/// Rejects a missing key, unsupported member, unsafe path, or disagreement
/// between persisted bytes and loaded settings. No cross-member atomicity.
pub async fn capture_settings(config: &Config, member: Member) -> io::Result<SettingsCapture> {
    let token = config
        .access_token
        .as_deref()
        .filter(|token| !token.is_empty())
        .ok_or_else(|| invalid("Recovery deployment key unavailable"))?;
    let (path, state) = match member {
        Member::Dsm | Member::Unraid | Member::Truenas => {
            let path = config.file.with_file_name(filename(member)?);
            let task = tokio::task::spawn_blocking(move || {
                let limit = MAX_SETTINGS_BYTES;
                capture_owned(&path, member, limit)
            });
            let Some(file) = task
                .await
                .map_err(|_| invalid("Recovery NAS capture interrupted"))??
            else {
                return Ok(SettingsCapture::Unconfigured);
            };
            validate_nas(member, file.bytes(), token)?;
            return Ok(SettingsCapture::Captured(file));
        }
        Member::Radarr => (&config.file, &config.settings),
        Member::Sonarr => (&config.sonarr_file, &config.sonarr),
        Member::Lidarr => (&config.lidarr_file, &config.lidarr),
        Member::Prowlarr => (&config.prowlarr_file, &config.prowlarr),
        Member::Plex => (&config.plex_file, &config.plex),
        Member::Quven => (&config.quven_file, &config.quven),
        Member::Jellyfin => (&config.jellyfin_file, &config.jellyfin),
        Member::Tdarr => (&config.tdarr_file, &config.tdarr),
        Member::QuvenMcp => {
            return capture(
                &config.quven_mcp_file,
                member,
                &config.quven_mcp,
                token,
                QUVEN_MCP_PURPOSE,
            )
            .await;
        }
        Member::PersonalIdentity
        | Member::PersonalMemory
        | Member::PersonalPlexIndex
        | Member::PersonalQuvenIndex
        | Member::PersonalJellyfinIndex
        | Member::PersonalPlexMetadata
        | Member::VerifiedPlaybackDatabase => {
            return Err(invalid("Not an encrypted settings member"));
        }
    };
    capture(path, member, state, token, SETTINGS_PURPOSE).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{models::RadarrSettings, security::crypto::encrypt};
    use aes_gcm::aead::{rand_core::RngCore, OsRng};
    use std::{fs, path::PathBuf};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let mut random = [0u8; 16];
            OsRng.fill_bytes(&mut random);
            let dir = std::env::temp_dir().join(format!(
                "vision-recovery-settings-{:032x}",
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

    fn settings() -> RadarrSettings {
        RadarrSettings {
            url: "https://example.invalid".into(),
            api_key: "fixture-not-secret".into(),
        }
    }

    #[tokio::test]
    async fn verifies_original_ciphertext_and_refuses_tampering_or_stale_state() {
        let fixture = Fixture::new();
        let config = crate::router_tests::test_state(&fixture.0);
        let token = config.access_token.as_deref().unwrap();
        let bytes = encrypt(&settings(), token).unwrap();
        fs::write(&config.file, &bytes).unwrap();
        *config.settings.write().await = Some(settings());
        let result = capture_settings(&config, Member::Radarr).await.unwrap();
        let SettingsCapture::Captured(file) = result else {
            panic!("expected configured member");
        };
        assert_eq!(file.bytes(), bytes);
        assert_eq!(fs::read(&config.file).unwrap(), bytes);
        let mut tampered = bytes.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        fs::write(&config.file, tampered).unwrap();
        assert!(capture_settings(&config, Member::Radarr).await.is_err());
        fs::write(&config.file, &bytes).unwrap();
        config.settings.write().await.as_mut().unwrap().api_key = "changed".into();
        assert!(capture_settings(&config, Member::Radarr).await.is_err());
        assert_eq!(fs::read(&config.file).unwrap(), bytes);
    }

    #[tokio::test]
    async fn only_absent_unconfigured_member_is_optional() {
        let fixture = Fixture::new();
        let config = crate::router_tests::test_state(&fixture.0);
        assert!(matches!(
            capture_settings(&config, Member::Radarr).await.unwrap(),
            SettingsCapture::Unconfigured
        ));
        *config.settings.write().await = Some(settings());
        assert!(capture_settings(&config, Member::Radarr).await.is_err());
        *config.settings.write().await = None;
        fs::write(&config.file, b"corrupt").unwrap();
        assert!(capture_settings(&config, Member::Radarr).await.is_err());
        let unsupported = capture_settings(&config, Member::PersonalIdentity).await;
        assert!(unsupported.is_err());
    }

    #[tokio::test]
    async fn quven_mcp_is_bound_to_its_own_ciphertext_purpose() {
        let fixture = Fixture::new();
        let config = crate::router_tests::test_state(&fixture.0);
        let token = config.access_token.as_deref().unwrap();
        let settings: crate::quven::mcp::McpSettings = serde_json::from_value(
            serde_json::json!({"apiKey":"qva_fixture_key","url":"https://example.invalid/mcp","enabled":false}),
        )
        .unwrap();
        let bytes =
            crate::security::crypto::encrypt_typed(&settings, token, QUVEN_MCP_PURPOSE).unwrap();
        fs::write(&config.quven_mcp_file, &bytes).unwrap();
        let wrong =
            crate::security::crypto::encrypt_typed(&settings, token, SETTINGS_PURPOSE).unwrap();
        *config.quven_mcp.write().await = Some(settings);
        let result = capture_settings(&config, Member::QuvenMcp).await.unwrap();
        let SettingsCapture::Captured(file) = result else {
            panic!("expected configured MCP member");
        };
        assert_eq!(file.bytes(), bytes);
        fs::write(&config.quven_mcp_file, wrong).unwrap();
        assert!(capture_settings(&config, Member::QuvenMcp).await.is_err());
    }

    #[tokio::test]
    async fn nas_bundle_preserves_ciphertext_and_checks_both_owners_offline() {
        use crate::security::crypto::encrypt_typed;
        use crate::storage::recovery_bundle::{prepare_bundle, validate_restore_package, Source};
        use serde_json::json;
        use std::sync::{atomic::AtomicBool, Arc};

        let fixture = Fixture::new();
        let c = crate::router_tests::test_state(&fixture.0);
        let key = c.access_token.as_deref().unwrap();
        let flag = || Arc::new(AtomicBool::new(false));
        let sources = [Source::NasSettings];
        let dsm = download_station::DSM_SETTINGS;
        let raid = unraid::SETTINGS;
        let account = json!({"url":"https://example.invalid","username":"u","password":"fixture"});
        let api = json!({"url":"https://example.invalid","apiKey":"fixture"});
        let account: download_station::DsmConnection = serde_json::from_value(account).unwrap();
        let api: unraid::Connection = serde_json::from_value(api).unwrap();
        let first = encrypt_typed(&account, key, dsm.purpose).unwrap();
        let second = encrypt_typed(&api, key, raid.purpose).unwrap();
        fs::write(fixture.0.join(dsm.filename), &first).unwrap();
        fs::write(fixture.0.join(raid.filename), &second).unwrap();
        let package = prepare_bundle(&c, &sources, flag()).await.unwrap();
        let bytes = package.bytes();
        let restored = validate_restore_package(bytes, &package.digest(), &flag()).unwrap();
        assert!(restored.requires_original_deployment_key());
        assert_eq!(restored.payload(Member::Dsm), Some(first.as_slice()));
        assert_eq!(restored.payload(Member::Unraid), Some(second.as_slice()));
        assert!(restored.extract_isolated(Some("wrong"), flag()).is_err());
        assert!(restored.extract_isolated(Some(key), flag()).is_ok());
        let owner = truenas::SETTINGS;
        let credentials: truenas::Connection = serde_json::from_value(json!({
            "url":"https://nas","username":"reader","apiKey":"test-only"
        }))
        .unwrap();
        let encrypted = encrypt_typed(&credentials, key, owner.purpose).unwrap();
        fs::write(fixture.0.join(owner.filename), &encrypted).unwrap();
        let package = prepare_bundle(&c, &[Source::TruenasSettings], flag())
            .await
            .unwrap();
        let bytes = package.bytes();
        let restored = validate_restore_package(bytes, &package.digest(), &flag()).unwrap();
        assert_eq!(
            restored.payload(Member::Truenas),
            Some(encrypted.as_slice())
        );
        assert!(restored.extract_isolated(Some(key), flag()).is_ok());
        fs::write(fixture.0.join(dsm.filename), &second).unwrap();
        assert!(prepare_bundle(&c, &sources, flag()).await.is_err());
    }
}
