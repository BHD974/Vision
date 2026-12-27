use super::super::*;
use aes_gcm::aead::Payload;
use hkdf::Hkdf;
use std::path::Path;
use tokio::io::AsyncWriteExt;

const FILE_MAGIC: &[u8; 4] = b"ARRM";
const FILE_HEADER: &[u8; 5] = b"ARRM\x01";
const GCM_NONCE_SIZE: usize = 12;
const GCM_TAG_SIZE: usize = 16;

/// Encodes hash and MAC bytes with the same lowercase hexadecimal format as older releases.
pub(crate) fn lower_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn derive_subkey(token: &str, purpose: &[u8]) -> Option<[u8; 32]> {
    let mut key = [0u8; 32];
    Hkdf::<Sha256>::new(Some(b"arrmanager-hkdf-v1"), token.as_bytes())
        .expand(purpose, &mut key)
        .ok()?;
    Some(key)
}

pub(crate) fn encrypt(settings: &RadarrSettings, token: &str) -> Result<Vec<u8>, ()> {
    encrypt_typed(settings, token, b"settings")
}

pub(crate) fn decrypt(data: &[u8], token: &str) -> Option<RadarrSettings> {
    let plaintext = if data.starts_with(FILE_MAGIC) {
        if !data.starts_with(FILE_HEADER)
            || data.len() < FILE_HEADER.len() + GCM_NONCE_SIZE + GCM_TAG_SIZE
        {
            return None;
        }
        let key = derive_subkey(token, b"settings")?;
        let cipher = Aes256Gcm::new_from_slice(&key).ok()?;
        let start = FILE_HEADER.len();
        cipher
            .decrypt(
                Nonce::from_slice(&data[start..start + GCM_NONCE_SIZE]),
                Payload {
                    msg: &data[start + GCM_NONCE_SIZE..],
                    aad: FILE_HEADER,
                },
            )
            .ok()?
    } else {
        if data.len() < GCM_NONCE_SIZE + GCM_TAG_SIZE {
            return None;
        }
        let key = Sha256::digest(token.as_bytes());
        let cipher = Aes256Gcm::new_from_slice(&key).ok()?;
        cipher
            .decrypt(
                Nonce::from_slice(&data[..GCM_NONCE_SIZE]),
                &data[GCM_NONCE_SIZE..],
            )
            .ok()?
    };
    serde_json::from_slice(&plaintext).ok()
}

/// Encrypts a typed integration configuration with a purpose-separated key.
pub(crate) fn encrypt_typed<T: serde::Serialize>(
    settings: &T,
    token: &str,
    purpose: &[u8],
) -> Result<Vec<u8>, ()> {
    let mut nonce = [0u8; GCM_NONCE_SIZE];
    OsRng.fill_bytes(&mut nonce);
    encode_versioned(settings, token, purpose, &nonce)
}

fn encode_versioned<T: serde::Serialize>(
    settings: &T,
    token: &str,
    purpose: &[u8],
    nonce: &[u8; GCM_NONCE_SIZE],
) -> Result<Vec<u8>, ()> {
    let key = derive_subkey(token, purpose).ok_or(())?;
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| ())?;
    let data = serde_json::to_vec(settings).map_err(|_| ())?;
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: &data,
                aad: FILE_HEADER,
            },
        )
        .map_err(|_| ())?;
    let mut result = FILE_HEADER.to_vec();
    result.extend_from_slice(nonce);
    result.extend_from_slice(&ciphertext);
    Ok(result)
}

/// Verifies exact persisted ciphertext against the already-loaded settings.
/// The existing nonce is used only for a local equality check; no new
/// ciphertext is returned, persisted or transmitted. Legacy data must first
/// pass the existing startup migration. No stored credentials are decrypted.
#[cfg(target_os = "linux")]
pub(crate) fn matches_current_ciphertext<T: serde::Serialize>(
    data: &[u8],
    settings: &T,
    token: &str,
    purpose: &[u8],
) -> bool {
    use subtle::ConstantTimeEq;

    if !data.starts_with(FILE_HEADER)
        || data.len() < FILE_HEADER.len() + GCM_NONCE_SIZE + GCM_TAG_SIZE
    {
        return false;
    }
    let start = FILE_HEADER.len();
    let Ok(nonce) = data[start..start + GCM_NONCE_SIZE].try_into() else {
        return false;
    };
    let expected = encode_versioned(settings, token, purpose, nonce);
    expected.is_ok_and(|bytes| bool::from(bytes.as_slice().ct_eq(data)))
}

/// Decrypts only authenticated, versioned typed integration settings.
pub(crate) fn decrypt_typed<T: serde::de::DeserializeOwned>(
    data: &[u8],
    token: &str,
    purpose: &[u8],
) -> Option<T> {
    if !data.starts_with(FILE_HEADER)
        || data.len() < FILE_HEADER.len() + GCM_NONCE_SIZE + GCM_TAG_SIZE
    {
        return None;
    }
    let key = derive_subkey(token, purpose)?;
    let cipher = Aes256Gcm::new_from_slice(&key).ok()?;
    let start = FILE_HEADER.len();
    let clear = cipher
        .decrypt(
            Nonce::from_slice(&data[start..start + GCM_NONCE_SIZE]),
            Payload {
                msg: &data[start + GCM_NONCE_SIZE..],
                aad: FILE_HEADER,
            },
        )
        .ok()?;
    serde_json::from_slice(&clear).ok()
}

async fn backup_legacy(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let backup = path.with_extension("enc.legacy.bak");
    match tokio::fs::read(&backup).await {
        Ok(existing) if existing == bytes => return Ok(()),
        Ok(_) => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "backup differs",
            ))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut options = tokio::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut output = options.open(&backup).await?;
    let result = async {
        output.write_all(bytes).await?;
        output.sync_all().await
    }
    .await;
    if result.is_err() {
        drop(output);
        let _ = tokio::fs::remove_file(&backup).await;
    }
    result
}

/// Loads encrypted integration credentials and migrates authenticated legacy files only.
pub(crate) async fn load_encrypted_settings(
    path: &Path,
    token: &str,
    service: &'static str,
) -> Option<RadarrSettings> {
    let data = match tokio::fs::read(path).await {
        Ok(data) => data,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => {
            tracing::warn!(service, "Encrypted settings could not be read");
            return None;
        }
    };
    let Some(settings) = decrypt(&data, token) else {
        tracing::warn!(service, "Encrypted settings could not be decrypted");
        return None;
    };
    if data.starts_with(FILE_MAGIC) {
        return Some(settings);
    }
    let Some(updated) = encrypt(&settings, token).ok() else {
        tracing::warn!(service, "Encrypted settings migration failed");
        return None;
    };
    if backup_legacy(path, &data).await.is_err()
        || crate::storage::json_file::JsonFile::<()>::new(path.to_path_buf())
            .save_bytes(&updated)
            .await
            .is_err()
    {
        tracing::warn!(service, "Encrypted settings migration was not saved");
        return None;
    }
    match tokio::fs::read(path).await {
        Ok(saved) if saved == updated && decrypt(&saved, token).is_some() => Some(settings),
        _ => {
            tracing::warn!(
                service,
                "Encrypted settings migration could not be verified"
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rustcrypto_upgrade_preserves_persisted_bytes() {
        let token = "vision-compatibility-fixture-token-not-secret";
        assert_eq!(
            lower_hex(&Sha256::digest(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            lower_hex(&derive_subkey(token, b"settings").unwrap()),
            "8b6dcacebba891fb8496dd2ebf8829f82eb6529df99289191a23c775da654962"
        );
        assert_eq!(
            lower_hex(&derive_subkey(token, b"portainer-delegation").unwrap()),
            "8174befab1ff6c123f5937efde1cccf28d4c8b2f4ba307c235d3573f755adf42"
        );
        assert_eq!(
            crate::security::session::sign(token, "fixture-session-payload").unwrap(),
            "42dd08cf2499d1e3f93a2622e7e097fc298b22ea5363ee0635c5b552abe03532"
        );
        // Independent HKDF-SHA256/AES-GCM vector; never generated by the code under test.
        let encrypted = [
            0x41, 0x52, 0x52, 0x4d, 0x01, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08,
            0x09, 0x0a, 0x0b, 0x3d, 0xd6, 0x51, 0x1a, 0x94, 0x1d, 0xa7, 0x9c, 0xfa, 0xcb, 0xd9,
            0x61, 0xe3, 0xb3, 0x23, 0xd6, 0xdc, 0xf0, 0x9e, 0x9b, 0x9c, 0x29, 0x63, 0xbb, 0xa8,
            0x39, 0xde, 0x2f, 0xe3, 0x87, 0x23, 0xd5, 0x7f, 0xd9, 0x36, 0x05, 0x52, 0x0c, 0x09,
            0x92, 0x5f, 0x2d, 0x9a, 0xe4, 0x18, 0xc8, 0x8d, 0x21, 0x0a, 0xb5, 0xa1, 0x61, 0x0f,
            0x6a, 0x97, 0xc8, 0xc0, 0x92, 0xf3, 0x7d, 0xc6, 0x09, 0x5f, 0x58, 0xa5, 0xdc, 0x7b,
            0xc6, 0x7a,
        ];
        let settings = decrypt(&encrypted, token).unwrap();
        assert_eq!(settings.url, "https://example.invalid");
        assert_eq!(settings.api_key, "fixture");
        assert!(decrypt(&encrypted, "wrong-token").is_none());
        assert!(decrypt_typed::<RadarrSettings>(&encrypted, token, b"settings").is_some());
        assert!(decrypt_typed::<RadarrSettings>(&encrypted, token, b"session").is_none());
    }

    #[test]
    fn versioned_settings_reject_unknown_version_and_legacy_key() {
        let token = "a-long-stable-admin-token-at-least-32";
        let settings = RadarrSettings {
            url: "http://radarr:7878".into(),
            api_key: "private".into(),
        };
        let encrypted = encrypt(&settings, token).unwrap();
        assert!(encrypted.starts_with(FILE_HEADER));
        assert_eq!(
            decrypt(&encrypted, token).unwrap().api_key,
            settings.api_key
        );
        assert!(decrypt(&encrypted, "wrong-token").is_none());
        let mut unknown = encrypted.clone();
        unknown[FILE_MAGIC.len()] = 2;
        assert!(decrypt(&unknown, token).is_none());
        let mut tampered = encrypted;
        tampered[FILE_HEADER.len() + GCM_NONCE_SIZE] ^= 1;
        assert!(decrypt(&tampered, token).is_none());
    }

    #[tokio::test]
    async fn legacy_migration_preserves_backup_and_rejects_wrong_token() {
        let token = "a-long-stable-admin-token-at-least-32";
        let settings = RadarrSettings {
            url: "http://sonarr:8989".into(),
            api_key: "legacy-private".into(),
        };
        let key = Sha256::digest(token.as_bytes());
        let cipher = Aes256Gcm::new_from_slice(&key).unwrap();
        let nonce = [0x35u8; GCM_NONCE_SIZE];
        let plaintext = serde_json::to_vec(&settings).unwrap();
        let mut legacy = nonce.to_vec();
        legacy.extend(
            cipher
                .encrypt(Nonce::from_slice(&nonce), plaintext.as_ref())
                .unwrap(),
        );

        let mut random = [0u8; 16];
        OsRng.fill_bytes(&mut random);
        let dir = std::env::temp_dir().join(format!(
            "arrmanager-migration-{:x}",
            u128::from_le_bytes(random)
        ));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("sonarr.enc");
        tokio::fs::write(&path, &legacy).await.unwrap();

        assert!(load_encrypted_settings(&path, "wrong-token", "Sonarr")
            .await
            .is_none());
        assert_eq!(tokio::fs::read(&path).await.unwrap(), legacy);
        assert!(load_encrypted_settings(&path, token, "Sonarr")
            .await
            .is_some());
        assert_eq!(
            tokio::fs::read(path.with_extension("enc.legacy.bak"))
                .await
                .unwrap(),
            legacy
        );
        assert!(tokio::fs::read(&path)
            .await
            .unwrap()
            .starts_with(FILE_HEADER));
        assert!(load_encrypted_settings(&path, token, "Sonarr")
            .await
            .is_some());
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
